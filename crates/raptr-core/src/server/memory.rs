//! The memory guide: how much RAM to give a server, from the game and this computer,
//! and a plain warning before the running servers would take too much of it.
//!
//! The rules are pure functions ([`typical_mb`], [`recommend_mb`], [`over_commit`]);
//! [`crate::Core::memory_guide`] fills them in with this computer's numbers.

use crate::catalog::recipe::Recipe;

/// Never suggest more than this share of the computer's memory (minus what the other
/// running servers are set to use).
const SUGGEST_SHARE: f64 = 0.5;
/// Warn when the running servers together would be set to use more than this share.
const WARN_SHARE: f64 = 0.75;
/// The smallest amount Raptr suggests, whatever the computer.
const FLOOR_MB: u64 = 512;

/// What a kind of server usually needs, in MB: enough for a few players, and plenty.
/// `modded` is a modpack (or a preset with mods).
pub fn typical_mb(recipe: &Recipe, modded: bool) -> Option<(u32, u32)> {
    let default = recipe
        .variables
        .iter()
        .find(|v| v.key == "MEMORY")?
        .default
        .parse::<u32>()
        .ok()?;
    if modded {
        return Some((4096, 8192));
    }
    // The same server type in Docker: `lib-minecraft-paper`.
    let id = recipe.id.strip_prefix("lib-").unwrap_or(&recipe.id);
    Some(match id {
        "minecraft-paper" | "minecraft-purpur" | "minecraft-folia" | "minecraft-custom-java" => {
            (2048, 4096)
        }
        "minecraft-vanilla" => (2048, 3072),
        "minecraft-fabric" => (3072, 6144),
        "minecraft-forge" | "minecraft-neoforge" => (4096, 8192),
        "minecraft-velocity" => (512, 1024),
        // Anything else: its own default, and up to twice that.
        _ => (default, default.saturating_mul(2)),
    })
}

/// The suggestion: the top of the usual range, held to half of the computer's memory
/// minus what the other running servers use, in 512 MB steps.
pub fn recommend_mb(typical: (u32, u32), total_mb: u64, others_mb: u64) -> u32 {
    let budget = ((total_mb as f64 * SUGGEST_SHARE) as u64).saturating_sub(others_mb);
    let wanted = u64::from(typical.1).min(budget);
    let stepped = wanted / 512 * 512;
    stepped.max(FLOOR_MB) as u32
}

/// A warning when `this_mb` plus the other running servers would be more than about
/// three quarters of the computer's memory.
pub fn over_commit(total_mb: u64, others_mb: u64, this_mb: u64) -> Option<String> {
    if total_mb == 0 {
        return None;
    }
    let sum = others_mb + this_mb;
    if (sum as f64) <= total_mb as f64 * WARN_SHARE {
        return None;
    }
    let what = if others_mb > 0 {
        format!(
            "With the servers already running, that's {} of this computer's {}.",
            gb(sum),
            gb(total_mb)
        )
    } else {
        format!("That's {} of this computer's {}.", gb(sum), gb(total_mb))
    };
    Some(format!(
        "{what} The computer may slow down, or a server may crash for lack of memory. \
         Give it less, or stop another server first."
    ))
}

/// "4 GB", "1.5 GB", "512 MB".
pub fn gb(mb: u64) -> String {
    if mb < 1024 {
        return format!("{mb} MB");
    }
    let gb = mb as f64 / 1024.0;
    if (gb - gb.round()).abs() < 0.05 {
        format!("{} GB", gb.round() as u64)
    } else {
        format!("{gb:.1} GB")
    }
}

/// The guide for one server, as the forms show it.
#[derive(Debug, Clone, PartialEq)]
pub struct MemoryGuide {
    pub recommended_mb: u32,
    /// This computer's memory.
    pub total_mb: u64,
    /// What the other running servers are set to use.
    pub others_mb: u64,
}

impl MemoryGuide {
    /// "Recommended: 4 GB · This computer has 16 GB".
    pub fn summary(&self) -> String {
        format!(
            "Recommended: {} · This computer has {}",
            gb(u64::from(self.recommended_mb)),
            gb(self.total_mb)
        )
    }

    /// The warning for giving the server `chosen_mb`, if any.
    pub fn warning(&self, chosen_mb: u64) -> Option<String> {
        over_commit(self.total_mb, self.others_mb, chosen_mb)
    }
}

/// This computer's memory, in MB.
pub fn total_memory_mb() -> u64 {
    static TOTAL: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *TOTAL.get_or_init(|| {
        let mut system = sysinfo::System::new();
        system.refresh_memory();
        system.total_memory() / (1024 * 1024)
    })
}

impl crate::Core {
    /// The memory guide for a recipe, or `None` when it has no memory setting.
    /// `except` leaves that server out of the running ones (its own Settings tab).
    pub fn memory_guide(
        &self,
        recipe: &Recipe,
        modded: bool,
        except: Option<&str>,
    ) -> Option<MemoryGuide> {
        let typical = typical_mb(recipe, modded)?;
        let total_mb = total_memory_mb();
        if total_mb == 0 {
            return None;
        }
        let others_mb = self
            .servers()
            .iter()
            .filter(|s| s.state.can_kill() && Some(s.config.id.as_str()) != except)
            .filter_map(|s| s.config.values.get("MEMORY")?.parse::<u64>().ok())
            .sum();
        Some(MemoryGuide {
            recommended_mb: recommend_mb(typical, total_mb, others_mb),
            total_mb,
            others_mb,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recipe(id: &str) -> Recipe {
        crate::catalog::recipe::built_in()
            .into_iter()
            .find(|r| r.id == id)
            .unwrap()
    }

    #[test]
    fn typical_ranges_per_game() {
        assert_eq!(
            typical_mb(&recipe("minecraft-paper"), false),
            Some((2048, 4096))
        );
        assert_eq!(
            typical_mb(&recipe("minecraft-forge"), false),
            Some((4096, 8192))
        );
        assert_eq!(
            typical_mb(&recipe("minecraft-velocity"), false),
            Some((512, 1024))
        );
        assert_eq!(
            typical_mb(&recipe("minecraft-fabric"), true),
            Some((4096, 8192))
        );
        // No memory setting, no guide.
        assert_eq!(typical_mb(&recipe("minecraft-bedrock"), false), None);
    }

    #[test]
    fn recommends_the_top_of_the_range_on_a_roomy_computer() {
        assert_eq!(recommend_mb((2048, 4096), 16 * 1024, 0), 4096);
        assert_eq!(recommend_mb((4096, 8192), 32 * 1024, 0), 8192);
    }

    #[test]
    fn never_more_than_half_minus_running_servers() {
        // 8 GB computer: half is 4 GB; modded wants 8.
        assert_eq!(recommend_mb((4096, 8192), 8 * 1024, 0), 4096);
        // 16 GB with 6 GB running: 8 - 6 = 2 GB left to suggest.
        assert_eq!(recommend_mb((2048, 4096), 16 * 1024, 6 * 1024), 2048);
        // Rounded down to 512 MB steps.
        assert_eq!(recommend_mb((2048, 4096), 7 * 1024, 0), 3584);
        // Nothing left: still the floor.
        assert_eq!(recommend_mb((2048, 4096), 4 * 1024, 4 * 1024), 512);
    }

    #[test]
    fn warns_past_three_quarters() {
        let total = 16 * 1024;
        assert_eq!(over_commit(total, 0, 4096), None);
        assert_eq!(over_commit(total, 8192, 4096), None); // exactly 75%
        let warning = over_commit(total, 8192, 6144).unwrap();
        assert!(
            warning.contains("14 GB of this computer's 16 GB"),
            "{warning}"
        );
        assert!(
            over_commit(total, 0, 14 * 1024)
                .unwrap()
                .starts_with("That's 14 GB")
        );
        assert_eq!(over_commit(0, 0, 4096), None);
    }

    #[test]
    fn summary_reads_plainly() {
        let guide = MemoryGuide {
            recommended_mb: 4096,
            total_mb: 16 * 1024,
            others_mb: 0,
        };
        assert_eq!(
            guide.summary(),
            "Recommended: 4 GB · This computer has 16 GB"
        );
        assert_eq!(gb(1536), "1.5 GB");
        assert_eq!(gb(512), "512 MB");
    }
}
