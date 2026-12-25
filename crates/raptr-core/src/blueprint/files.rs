//! A server's files from its blueprint: layers of `copy`, `merge` and `seed`, in order,
//! as what each file on the server should hold. Templates (`.tmpl`) are filled in as
//! they're read, so later layers build on the finished file, and only the finished file
//! goes to the server.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use indexmap::IndexMap;

use super::apply::{Content, Desired, State, Values, What, file_sha256, inside_repo};
use super::format::{Entry, Files, Format, is_settings};
use super::{merge, template};
use crate::{Error, Result};

/// `into` + a relative path, as a server path with `/`.
pub(super) fn join(into: &str, rel: &str) -> String {
    let into = into.trim_matches('/');
    let rel = rel.trim_start_matches("./");
    if into.is_empty() {
        rel.to_string()
    } else if rel.is_empty() {
        into.to_string()
    } else {
        format!("{into}/{rel}")
    }
}

pub(super) fn file_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}

/// The server's own file, as bytes; `None` when it isn't there.
fn current(folder: &Path, rel: &str) -> Option<Vec<u8>> {
    let path = folder.join(rel);
    std::fs::symlink_metadata(&path)
        .ok()
        .filter(|m| m.is_file())
        .and_then(|_| std::fs::read(&path).ok())
}

/// `config.yml.tmpl` → `config.yml`; `None` when it isn't a template.
fn filled_name(path: &str) -> Option<&str> {
    path.strip_suffix(".tmpl")
        .filter(|p| !p.is_empty() && !p.ends_with('/'))
}

/// A plan's files as they're gathered.
pub(super) struct Building<'a> {
    pub root: &'a Path,
    pub folder: &'a Path,
    pub old: &'a State,
    /// What templates are filled in with; `None` leaves them for later.
    pub values: Option<Values<'a>>,
    /// The server's secrets, by name.
    pub secrets: &'a [String],
    pub desired: IndexMap<String, Desired>,
    pub deletes: Vec<String>,
    pub removed: BTreeSet<String>,
    pub notes: Vec<String>,
    /// Files that can't be made yet: a template's values aren't all there.
    pub waiting: BTreeMap<String, What>,
    /// Values with nothing set, and the templates that use them.
    pub missing: BTreeMap<String, Vec<String>>,
    /// Files filled in with a password or a secret.
    pub secret_files: BTreeSet<String>,
    /// Every `seed`, there already or not: the server's own, never taken away.
    pub seeds: BTreeSet<String>,
}

impl<'a> Building<'a> {
    pub fn new(
        root: &'a Path,
        folder: &'a Path,
        old: &'a State,
        values: Option<Values<'a>>,
        secrets: &'a [String],
    ) -> Self {
        Self {
            root,
            folder,
            old,
            values,
            secrets,
            desired: IndexMap::new(),
            deletes: Vec::new(),
            removed: old.removed.clone(),
            notes: Vec::new(),
            waiting: BTreeMap::new(),
            missing: BTreeMap::new(),
            secret_files: BTreeSet::new(),
            seeds: BTreeSet::new(),
        }
    }

    pub fn put(&mut self, rel: String, content: Content, what: What) -> Result<()> {
        not_settings(&rel)?;
        self.waiting.remove(&rel);
        self.desired.insert(rel, Desired { content, what });
        Ok(())
    }

    /// `rel` can't be made until its values are there.
    fn wait(&mut self, rel: String, what: What) -> Result<()> {
        not_settings(&rel)?;
        self.desired.shift_remove(&rel);
        self.waiting.insert(rel, what);
        Ok(())
    }

    /// Fills in the template `src` (called `name` in errors) for the server's `rel`.
    /// `None` when its values aren't all there.
    fn fill(&mut self, name: &str, src: &Path, rel: &str) -> Result<Option<String>> {
        let text = String::from_utf8(std::fs::read(src).map_err(Error::io("read", src))?)
            .map_err(|_| Error::InvalidState(format!("{name} isn't a text file.")))?;
        if template::names(&text).iter().any(|n| {
            (n.starts_with("db.") && (n.ends_with(".password") || n.ends_with(".url")))
                || self.secrets.contains(n)
        }) {
            self.secret_files.insert(rel.to_string());
        }
        let Some(values) = self.values else {
            return Ok(None);
        };
        match template::render(&text, values) {
            Ok(filled) => Ok(Some(filled)),
            Err(names) => {
                for n in names {
                    self.missing.entry(n).or_default().push(name.to_string());
                }
                Ok(None)
            }
        }
    }

    /// The files of `files`, in order, on top of what's there.
    pub fn add(&mut self, files: &Files) -> Result<()> {
        for entry in files.copy.list() {
            for (to, src) in self.entry_files(&entry, true)? {
                self.copy(to, src)?;
            }
        }
        for m in &files.merge {
            self.merge(m)?;
        }
        for entry in files.seed.list() {
            for (to, src) in self.entry_files(&entry, false)? {
                self.seed(to, src)?;
            }
        }
        for path in &files.remove {
            if !self.old.removed.contains(path) {
                if self.folder.join(path).is_file() {
                    self.deletes.push(path.clone());
                }
                self.removed.insert(path.clone());
            }
        }
        Ok(())
    }

    /// Each file of a `copy` or `seed` entry: where it goes, and where it is. A symlink
    /// in a folder is an error, or just left out without `refuse_links`.
    fn entry_files(&self, entry: &Entry, refuse_links: bool) -> Result<Vec<(String, PathBuf)>> {
        let src = inside_repo(self.root, &entry.file)?;
        if !src.is_dir() {
            let to = if entry.into.is_empty() || entry.into.ends_with('/') {
                join(&entry.into, &file_name(&entry.file))
            } else {
                entry.into.clone()
            };
            // Named without `.tmpl` on the server, it's a template all the same.
            let to = if filled_name(&entry.file).is_some() && filled_name(&to).is_none() {
                format!("{to}.tmpl")
            } else {
                to
            };
            return Ok(vec![(to, src)]);
        }
        let mut out = Vec::new();
        for item in walkdir::WalkDir::new(&src)
            .follow_links(false)
            .sort_by_file_name()
        {
            let item = item.map_err(|e| Error::Other(e.to_string()))?;
            if refuse_links && item.file_type().is_symlink() {
                return Err(Error::InvalidState(format!(
                    "{} is a symlink; blueprints copy real files only.",
                    item.path().display()
                )));
            }
            if !item.file_type().is_file() || item.file_name() == ".DS_Store" {
                continue;
            }
            let rel = item
                .path()
                .strip_prefix(&src)
                .map_err(|e| Error::Other(e.to_string()))?
                .to_string_lossy()
                .replace('\\', "/");
            out.push((join(&entry.into, &rel), item.path().to_path_buf()));
        }
        Ok(out)
    }

    fn copy(&mut self, to: String, src: PathBuf) -> Result<()> {
        let Some(rel) = filled_name(&to) else {
            self.secret_files.remove(&to);
            return self.put(to, Content::File(src), What::Copy);
        };
        self.secret_files.remove(rel);
        match self.fill(&to, &src, rel)? {
            Some(text) => self.put(
                rel.to_string(),
                Content::Bytes(text.into_bytes()),
                What::Template,
            ),
            None => self.wait(rel.to_string(), What::Template),
        }
    }

    fn merge(&mut self, m: &super::format::Merge) -> Result<()> {
        // Into a template: into the file it makes.
        let (into, is_template) = match filled_name(&m.into) {
            Some(rel) => (rel, true),
            None => (m.into.as_str(), filled_name(&m.file).is_some()),
        };
        let format = m
            .format
            .or_else(|| Format::of(into))
            .ok_or_else(|| Error::InvalidState(format!("Can't tell {into}'s format.")))?;
        let overlay_path = inside_repo(self.root, &m.file)?;
        // A merge into a file the blueprint copies stays the blueprint's.
        let what = match self
            .desired
            .get(into)
            .map(|d| &d.what)
            .or_else(|| self.waiting.get(into))
        {
            Some(w @ (What::Copy | What::Template)) => w.clone(),
            _ => What::Merge,
        };
        let waiting = self.waiting.contains_key(into);
        let base = match self.desired.get(into) {
            Some(d) => Some(d.content.read()?),
            None if waiting => None,
            None => current(self.folder, into),
        };
        if base.is_none() && !waiting && !m.create {
            self.notes.push(format!(
                "{into} isn't there yet: it's merged at the first sync after the server makes it."
            ));
            return Ok(());
        }
        let overlay = if is_template {
            self.fill(&m.file, &overlay_path, into)?
        } else {
            Some(std::fs::read_to_string(&overlay_path).map_err(Error::io("read", &overlay_path))?)
        };
        let Some(overlay) = overlay.filter(|_| !waiting) else {
            return self.wait(into.to_string(), what);
        };
        let base = String::from_utf8(base.unwrap_or_default())
            .map_err(|_| Error::InvalidState(format!("{into} isn't a text file.")))?;
        let merged = merge::merge(format, &base, &overlay)
            .map_err(|e| Error::InvalidState(format!("Merging {} into {into}: {e}", m.file)))?;
        if merged.comments_lost {
            self.notes.push(format!(
                "{into} was written again without its comments (it's too unusual to edit by line)."
            ));
        }
        self.put(
            into.to_string(),
            Content::Bytes(merged.text.into_bytes()),
            what,
        )
    }

    fn seed(&mut self, to: String, src: PathBuf) -> Result<()> {
        let rel = filled_name(&to).unwrap_or(&to).to_string();
        let planned = self.desired.contains_key(&rel) || self.waiting.contains_key(&rel);
        if !planned {
            self.seeds.insert(rel.clone());
        }
        let is_template = rel != to;
        // Raptr 0.1 put the template itself beside the file it made, and kept no note of
        // it: on a server synced before, one that's still the repo's goes.
        if is_template
            && !self.old.owned.is_empty()
            && current(self.folder, &to).is_some()
            && file_sha256(&self.folder.join(&to))? == file_sha256(&src)?
        {
            self.deletes.push(to.clone());
        }
        if planned || self.folder.join(&rel).exists() {
            return Ok(());
        }
        if !is_template {
            return self.put(rel, Content::File(src), What::Seed);
        }
        match self.fill(&to, &src, &rel)? {
            Some(text) => self.put(rel, Content::Bytes(text.into_bytes()), What::Seed),
            None => self.wait(rel, What::Seed),
        }
    }
}

fn not_settings(rel: &str) -> Result<()> {
    if is_settings(rel) {
        return Err(Error::InvalidState(
            "A blueprint can't write raptr.toml, Raptr's own settings.".into(),
        ));
    }
    Ok(())
}
