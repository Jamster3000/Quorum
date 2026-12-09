//! Device performance measurement for the desktop client.
//!
//! Samples CPU, memory, swap, load, and temperature information via
//! `sysinfo` and reduces it to a single "high"/"medium"/"low" tier that
//! the frontend uses to scale back heavy operations on weaker devices.

use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};
use sysinfo::{Components, System};

/// The most recently computed performance tier and when it was computed.
struct CachedPerformanceTier {
    /// The cached tier, e.g. "high", "medium", or "low".
    tier: String,
    /// When the tier was last computed; used for the 60-second cache window.
    last_updated: Instant,
}

/// Process-wide cache for the performance tier, refreshed at most once a
/// minute so repeated IPC calls do not rescan the system every time.
static CACHED_TIER: LazyLock<Arc<Mutex<CachedPerformanceTier>>> = LazyLock::new(|| {
    Arc::new(Mutex::new(CachedPerformanceTier {
        tier: "medium".to_string(),
        last_updated: Instant::now() - Duration::from_secs(10),
    }))
});

/// Used to get an understanding of device power
///
/// The function gets various system information (see below) and then calculates
/// a score which returns "high", "medium" or "low".
/// This function has many uses but is ideal for tweaking settings or internal things to
/// operate on the user's device more efficiently.
///
/// This is dynamic in a way that, if a "high" rated device has low system resources available. For example, such that a heavy operation could
/// cause the device to freeze or "lag". This function will not return "high" even though the device is capable of it.
/// This is to ensure that the user has a good experience and does not have to deal with a "laggy" application due to quantity of resources.
///
/// Below is what system information this function looks at
/// - CPU Core count
/// - CPU frequency in MHz
/// - Total RAM/memory
/// - Used RAM/memory
/// - System load (1-minute average)
///
/// # Errors
///
/// Returns an `Err` when the system information cannot be read from `sysinfo`.
///
/// # Panics
///
/// Panics if the tier cache mutex is poisoned by another thread panicking
/// while holding it, or if the system reports no CPUs at all.
///
/// # Returns
/// - "high" if the device is capable of running heavy operations without lagging
/// - "medium" if the device is capable of running medium operations without lagging
/// - "low" if the device is not capable of running medium or heavy operations without lagging
///
/// # Example
/// ```rust,ignore
/// // Tauri command: invoked from the frontend via IPC, e.g.
/// // invoke("get_performance_tier"). The `commands` module is private,
/// // so doctests cannot link against it.
/// let performance_tier = get_performance_tier().await.unwrap();
/// assert!(performance_tier == "high" || performance_tier == "medium" || performance_tier == "low");
/// ```
#[tauri::command]
pub async fn get_performance_tier() -> Result<String, String> {
    //Keep a cached result for 1 minute so each call isn't constantly calculating all the time
    let mut cached = CACHED_TIER.lock().unwrap();
    if cached.last_updated.elapsed() < Duration::from_secs(60) {
        return Ok(cached.tier.clone());
    }

    let mut system = System::new_all().map_err(|e| e.to_string())?;
    system.refresh_all();

    // CPU information
    let cpu_cores = system.cpus().len();
    let cpu_speed_mhz = system.cpus()[0].frequency();

    // Memory Information
    let total_memory_mb = system.total_memory() / (1024 * 1024);
    let used_memory_mb = system.used_memory() / (1024 * 1024);

    // Swap Information
    let total_swap_mb = system.total_swap() / (1024 * 1024);
    let used_swap_mb = system.used_swap() / (1024 * 1024);
    let swap_usage_percentage = if total_swap_mb > 0 {
        (used_swap_mb as f64 / total_swap_mb as f64) * 100.0
    } else {
        0.0
    };

    // System load (1-minute average). Returns Err on platforms without load
    // averages (e.g. Windows), where it falls back to 0.0 (no load penalty).
    let load_avg = System::load_average().map(|l| l.one).unwrap_or(0.0);

    //Components temperatures
    // If the component list can't be read, treat it as no temperature data.
    let components = Components::new_with_refreshed_list().ok();
    let max_cpu_temp = components
        .iter()
        .flat_map(|c| c.iter())
        .filter(|c| c.label().to_lowercase().contains("cpu"))
        .filter_map(|c| c.temperature())
        .max_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal))
        .unwrap_or(0.0);

    // Calculate a performance score
    let temp_penalty = if max_cpu_temp > 80.0 {
        0.5
    }
    // High temperature
    else if max_cpu_temp > 60.0 {
        0.2
    }
    // Moderate temperature
    else {
        0.0
    }; // No penalty
    let cpu_score = if cpu_cores >= 8 {
        3.0 - temp_penalty
    } else if cpu_cores >= 4 {
        2.0 - temp_penalty
    } else {
        1.0 - temp_penalty
    };
    let cpu_speed_score = if cpu_speed_mhz >= 3000 {
        3.0
    } else if cpu_speed_mhz >= 2000 {
        2.0
    } else {
        1.0
    };
    let available_memory_mb = total_memory_mb - used_memory_mb;
    let swap_penalty = if swap_usage_percentage > 50.0 {
        0.5
    } else if swap_usage_percentage > 20.0 {
        0.2
    } else {
        0.0
    };
    let memory_score = if available_memory_mb >= 12_000 {
        3.0 - swap_penalty
    } else if available_memory_mb >= 6_000 {
        2.0 - swap_penalty
    } else {
        1.0 - swap_penalty
    };
    let load_score = if load_avg < 1.0 {
        3.0
    } else if load_avg < 2.0 {
        2.0
    } else {
        1.0
    };

    // Weighted score
    let performance_score =
        (cpu_score * 0.3) + (cpu_speed_score * 0.2) + (memory_score * 0.3) + (load_score * 0.2);

    // Determine tier
    let tier = if performance_score >= 2.5 {
        "high"
    } else if performance_score >= 1.5 {
        "medium"
    } else {
        "low"
    };

    cached.tier = tier.to_string();
    cached.last_updated = Instant::now();
    Ok(tier.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tier_is_one_of_the_three_expected_values() {
        let tier = tauri::async_runtime::block_on(get_performance_tier()).unwrap();
        assert!(
            tier == "high" || tier == "medium" || tier == "low",
            "unexpected tier: {tier}"
        );
    }

    #[test]
    fn repeated_calls_within_the_cache_window_return_the_same_tier() {
        let first = tauri::async_runtime::block_on(get_performance_tier()).unwrap();
        let second = tauri::async_runtime::block_on(get_performance_tier()).unwrap();
        assert_eq!(
            first, second,
            "a second call inside the 60s cache window should return the cached tier"
        );
    }

    #[test]
    fn cache_is_refreshed_after_a_forced_recompute() {
        {
            let mut cached = CACHED_TIER.lock().unwrap();
            cached.last_updated = Instant::now() - Duration::from_secs(120);
        }

        let tier = tauri::async_runtime::block_on(get_performance_tier()).unwrap();

        let cached = CACHED_TIER.lock().unwrap();
        assert_eq!(cached.tier, tier, "cache should hold the recomputed tier");
        assert!(
            cached.last_updated.elapsed() < Duration::from_secs(5),
            "cache timestamp should have been reset by the recompute"
        );
    }
}
