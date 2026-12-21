//! The hottest CPU sensor, from `/sys/class/hwmon`.

use std::{fs, path::Path};

use anyhow::{Context, Result};

use super::Measured;

/// Drivers that measure the CPU (Intel, AMD, ARM boards).
const CPU_DRIVERS: &[&str] = &["coretemp", "k10temp", "zenpower", "cpu_thermal"];

pub fn measure() -> Measured {
    hottest(Path::new("/sys/class/hwmon"))?.context("no CPU temperature sensor found")
}

fn hottest(folder: &Path) -> Result<Option<(f64, String)>> {
    let mut best: Option<(f64, String)> = None;
    for sensor in fs::read_dir(folder).context("this system has no sensors")?.flatten() {
        let driver = fs::read_to_string(sensor.path().join("name")).unwrap_or_default();
        let driver = driver.trim();
        if !CPU_DRIVERS.contains(&driver) {
            continue;
        }
        for file in fs::read_dir(sensor.path())?.flatten() {
            let name = file.file_name();
            let name = name.to_string_lossy();
            if !(name.starts_with("temp") && name.ends_with("_input")) {
                continue;
            }
            // Thousandths of a degree. A sensor that is asleep cannot be read.
            let Ok(text) = fs::read_to_string(file.path()) else { continue };
            let Ok(value) = text.trim().parse::<f64>() else { continue };
            let degrees = value / 1000.0;
            if best.as_ref().is_none_or(|(hottest, _)| degrees > *hottest) {
                best = Some((degrees, driver.to_string()));
            }
        }
    }
    Ok(best)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_hottest_cpu_sensor() {
        let folder = std::env::temp_dir().join(format!("codeblue-hwmon-{}", std::process::id()));
        for (path, text) in [
            ("hwmon0/name", "nvme\n"),
            ("hwmon0/temp1_input", "99000\n"),
            ("hwmon1/name", "coretemp\n"),
            ("hwmon1/temp1_input", "51000\n"),
            ("hwmon1/temp2_input", "63500\n"),
            ("hwmon1/temp2_max", "100000\n"),
            ("hwmon1/temp3_input", "broken\n"),
        ] {
            let path = folder.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        let found = hottest(&folder);
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(found.unwrap(), Some((63.5, "coretemp".into())));
        assert!(hottest(&folder).is_err());
    }
}
