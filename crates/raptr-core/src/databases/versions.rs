//! The versions table (`versions.json`): per engine, its version lines and the patch
//! releases Raptr has tested, each pinned by its multi-arch index digest. A host runs one
//! of them (`DbHost::image`); a newer patch of its line is an update, another line a
//! major move (`updates`).

use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::LazyLock;

use serde::Deserialize;

use super::DbEngine;

/// One tested release: "11.4.14", pinned as `mariadb:11.4.14@sha256:…`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Release {
    pub version: String,
    pub image: String,
    /// When the image was pushed (YYYY-MM-DD).
    pub pushed: String,
}

/// A version line ("11.4") and its releases, oldest first.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Line {
    pub line: String,
    pub releases: Vec<Release>,
}

impl Line {
    pub fn newest(&self) -> &Release {
        self.releases.last().expect("every line has a release")
    }
}

static TABLE: LazyLock<HashMap<String, Vec<Line>>> = LazyLock::new(|| {
    let mut all: HashMap<String, serde_json::Value> =
        serde_json::from_str(include_str!("versions.json")).expect("versions.json is JSON");
    all.remove("_comment");
    all.into_iter()
        .map(|(engine, lines)| {
            let lines: Vec<Line> = serde_json::from_value(lines).expect("versions.json's lines");
            (engine, lines)
        })
        .collect()
});

/// The engine's lines, oldest first; the first is what new hosts get.
pub fn lines(engine: DbEngine) -> &'static [Line] {
    TABLE.get(engine.id()).map_or(&[], Vec::as_slice)
}

/// The line new hosts get, and its newest release.
pub fn default_release(engine: DbEngine) -> (&'static Line, &'static Release) {
    let line = lines(engine).first().expect("every engine has a line");
    (line, line.newest())
}

/// `sha256:…` of a pinned image (the whole text when it has none).
pub fn digest(image: &str) -> &str {
    image.split_once('@').map_or(image, |(_, d)| d)
}

/// The line and release a host's image is, by its digest.
pub fn find(engine: DbEngine, image: &str) -> Option<(&'static Line, &'static Release)> {
    let want = digest(image);
    lines(engine).iter().find_map(|l| {
        l.releases
            .iter()
            .find(|r| digest(&r.image) == want)
            .map(|r| (l, r))
    })
}

/// Compares dotted versions by their numbers: 11.4.9 < 11.4.10.
pub fn compare(a: &str, b: &str) -> Ordering {
    let nums = |v: &str| -> Vec<u64> { v.split('.').map(|p| p.parse().unwrap_or(0)).collect() };
    nums(a).cmp(&nums(b))
}

/// The release `want` names: a line ("11.8", its newest) or a release ("11.8.9");
/// without one, the newest of the line new hosts get.
pub fn pick(
    engine: DbEngine,
    want: Option<&str>,
) -> Result<(&'static Line, &'static Release), String> {
    let Some(want) = want.map(str::trim).filter(|w| !w.is_empty()) else {
        return Ok(default_release(engine));
    };
    for l in lines(engine) {
        if l.line == want {
            return Ok((l, l.newest()));
        }
        if let Some(r) = l.releases.iter().find(|r| r.version == want) {
            return Ok((l, r));
        }
    }
    Err(format!(
        "Raptr hasn't tested {} {want}. It runs {}.",
        engine.name(),
        known(engine)
    ))
}

/// "11.4.13, 11.4.14, 11.8.8 and 11.8.9".
fn known(engine: DbEngine) -> String {
    let all: Vec<&str> = lines(engine)
        .iter()
        .flat_map(|l| l.releases.iter().map(|r| r.version.as_str()))
        .collect();
    match all.as_slice() {
        [] => String::new(),
        [one] => (*one).to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// What a host on `line` running `image` can move to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Updates {
    /// The release it runs, when the table has it.
    pub current: Option<&'static Release>,
    /// A newer patch of its line: an update in place.
    pub patch: Option<&'static Release>,
    /// Newer lines, each with its newest release: major moves, into a new volume.
    pub majors: Vec<(&'static Line, &'static Release)>,
}

pub fn updates(engine: DbEngine, line: &str, image: &str) -> Updates {
    let current = find(engine, image).map(|(_, r)| r);
    let own = lines(engine).iter().find(|l| l.line == line);
    let patch = own.map(Line::newest).filter(|newest| match current {
        Some(c) => compare(&newest.version, &c.version) == Ordering::Greater,
        // Not in the table (anymore): its line's newest is the way back onto it.
        None => digest(&newest.image) != digest(image),
    });
    let majors = lines(engine)
        .iter()
        .filter(|l| compare(&l.line, line) == Ordering::Greater)
        .map(|l| (l, l.newest()))
        .collect();
    Updates {
        current,
        patch,
        majors,
    }
}

/// Where a host goes for `to` (a line or a release; empty: its patch update).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// A newer release of its own line, on the same volume.
    Patch(&'static Release),
    /// Another, newer line: dumped and restored into a new volume.
    Major(&'static Line, &'static Release),
}

pub fn target(
    engine: DbEngine,
    line: &str,
    image: &str,
    to: Option<&str>,
) -> Result<Target, String> {
    let options = updates(engine, line, image);
    let Some(to) = to.map(str::trim).filter(|t| !t.is_empty()) else {
        return options
            .patch
            .map(Target::Patch)
            .ok_or_else(|| "It's up to date: no newer release of its version is out.".to_string());
    };
    let (l, r) = pick(engine, Some(to))?;
    if l.line == line {
        let newer = options
            .current
            .is_none_or(|c| compare(&r.version, &c.version) == Ordering::Greater);
        return if newer && digest(&r.image) != digest(image) {
            Ok(Target::Patch(r))
        } else {
            Err(format!("It already runs {} or newer.", r.version))
        };
    }
    if compare(&l.line, line) == Ordering::Less {
        return Err(format!(
            "{} can't go back to an older version ({}). Restore a backup into a new host instead.",
            engine.name(),
            l.line
        ));
    }
    Ok(Target::Major(l, r))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [DbEngine; 5] = [
        DbEngine::Mariadb,
        DbEngine::Mysql,
        DbEngine::Postgres,
        DbEngine::Valkey,
        DbEngine::Mongodb,
    ];

    #[test]
    fn the_table_is_pinned_and_in_order() {
        for engine in ALL {
            let lines = lines(engine);
            // MySQL's one line: 9.x has no mysql_native_password for old drivers.
            let least = if engine == DbEngine::Mysql { 1 } else { 2 };
            assert!(lines.len() >= least, "{engine:?}");
            for pair in lines.windows(2) {
                assert_eq!(compare(&pair[0].line, &pair[1].line), Ordering::Less);
            }
            for l in lines {
                assert!(!l.releases.is_empty());
                for pair in l.releases.windows(2) {
                    let (a, b) = (&pair[0].version, &pair[1].version);
                    assert_eq!(compare(a, b), Ordering::Less, "{a} {b}");
                }
                for r in &l.releases {
                    assert!(r.version.starts_with(&format!("{}.", l.line)), "{r:?}");
                    let (name, digest) = r.image.split_once("@sha256:").unwrap();
                    assert_eq!(digest.len(), 64, "{r:?}");
                    assert!(digest.chars().all(|c| c.is_ascii_hexdigit()));
                    assert!(name.ends_with(&format!(":{}", r.version)), "{r:?}");
                    assert_eq!(r.pushed.len(), 10);
                }
            }
        }
    }

    #[test]
    fn hosts_from_before_the_table_run_one_of_its_releases() {
        // `EngineSpec::image`, what hosts made before images were recorded run.
        for engine in ALL {
            let image = super::super::engines::spec(engine).image;
            let (line, release) = find(engine, image).expect("in the table");
            assert_eq!(line.line, super::super::engines::spec(engine).version);
            assert_eq!(digest(&release.image), digest(image));
        }
    }

    #[test]
    fn versions_compare_by_number() {
        assert_eq!(compare("11.4.9", "11.4.10"), Ordering::Less);
        assert_eq!(compare("17", "18"), Ordering::Less);
        assert_eq!(compare("8.1", "9.1"), Ordering::Less);
        assert_eq!(compare("11.8", "11.4"), Ordering::Greater);
        assert_eq!(compare("17.12", "17.12"), Ordering::Equal);
    }

    #[test]
    fn picking_a_version() {
        let (l, r) = pick(DbEngine::Mariadb, None).unwrap();
        assert_eq!((l.line.as_str(), r.version.as_str()), ("11.4", "11.4.14"));
        let (l, r) = pick(DbEngine::Mariadb, Some("11.8")).unwrap();
        assert_eq!((l.line.as_str(), r.version.as_str()), ("11.8", "11.8.9"));
        let (_, r) = pick(DbEngine::Mariadb, Some("11.4.13")).unwrap();
        assert_eq!(r.version, "11.4.13");
        let e = pick(DbEngine::Mariadb, Some("10.6")).unwrap_err();
        assert!(e.contains("11.4.13, 11.4.14, 11.8.8 and 11.8.9"), "{e}");
        let (l, _) = pick(DbEngine::Postgres, Some("18")).unwrap();
        assert_eq!(l.line, "18");
    }

    #[test]
    fn what_a_host_can_move_to() {
        let old = &pick(DbEngine::Mariadb, Some("11.4.13")).unwrap().1.image;
        let new = &pick(DbEngine::Mariadb, Some("11.4.14")).unwrap().1.image;
        let u = updates(DbEngine::Mariadb, "11.4", old);
        assert_eq!(u.current.unwrap().version, "11.4.13");
        assert_eq!(u.patch.unwrap().version, "11.4.14");
        assert_eq!(u.majors.len(), 1);
        assert_eq!(u.majors[0].0.line, "11.8");
        assert_eq!(u.majors[0].1.version, "11.8.9");

        let u = updates(DbEngine::Mariadb, "11.4", new);
        assert!(u.patch.is_none());
        // The newest line has nowhere to go.
        let top = &pick(DbEngine::Mariadb, Some("11.8")).unwrap().1.image;
        let u = updates(DbEngine::Mariadb, "11.8", top);
        assert!(u.patch.is_none() && u.majors.is_empty());
        // An image the table no longer has: its line's newest brings it back.
        let gone = "mariadb:11.4.2@sha256:e59ba8783bf7bc02a4779f103bb0d8751ac0e10f9471089709608377eded7aa8";
        let u = updates(DbEngine::Mariadb, "11.4", gone);
        assert!(u.current.is_none());
        assert_eq!(u.patch.unwrap().version, "11.4.14");
    }

    #[test]
    fn update_targets() {
        let old = &pick(DbEngine::Mariadb, Some("11.4.13")).unwrap().1.image;
        let new = &pick(DbEngine::Mariadb, Some("11.4.14")).unwrap().1.image;
        let t = target(DbEngine::Mariadb, "11.4", old, None).unwrap();
        assert!(matches!(t, Target::Patch(r) if r.version == "11.4.14"));
        let t = target(DbEngine::Mariadb, "11.4", old, Some("11.4.14")).unwrap();
        assert!(matches!(t, Target::Patch(_)));
        assert!(target(DbEngine::Mariadb, "11.4", new, None).is_err());
        assert!(target(DbEngine::Mariadb, "11.4", new, Some("11.4.13")).is_err());
        assert!(target(DbEngine::Mariadb, "11.4", new, Some("11.4")).is_err());
        let t = target(DbEngine::Mariadb, "11.4", new, Some("11.8")).unwrap();
        assert!(matches!(t, Target::Major(l, r) if l.line == "11.8" && r.version == "11.8.9"));
        let top = &pick(DbEngine::Mariadb, Some("11.8")).unwrap().1.image;
        let e = target(DbEngine::Mariadb, "11.8", top, Some("11.4")).unwrap_err();
        assert!(e.contains("can't go back"), "{e}");
        let old = &pick(DbEngine::Mongodb, Some("9.0.4")).unwrap().1.image;
        let u = updates(DbEngine::Mongodb, "9.0", old);
        assert_eq!(u.patch.map(|r| r.version.as_str()), Some("9.0.8"));
        assert!(u.majors.is_empty());
        // 8.0.34 refuses to start on Linux 6.19 and newer (SERVER-121912): gone from the
        // table, a host still on it is offered 8.0.38.
        let gone =
            "mongo:8.0.34@sha256:b9924c330a8bbc5800fe9c69f04a84e221eca7b28fd049a0354147d9908fa142";
        let u = updates(DbEngine::Mongodb, "8.0", gone);
        assert!(u.current.is_none());
        assert_eq!(u.patch.map(|r| r.version.as_str()), Some("8.0.38"));
        assert_eq!(
            u.majors
                .iter()
                .map(|(l, _)| l.line.as_str())
                .collect::<Vec<_>>(),
            ["9.0"]
        );
        let t = target(DbEngine::Valkey, "8.1", "x", Some("9.1")).unwrap();
        assert!(matches!(t, Target::Major(l, _) if l.line == "9.1"));
    }
}
