//! 실행 중 남기는 파일(로그인 프로필, 첫 실행 기록)을 두는 곳. 레포 밖에 둔다. TL_DATA_DIR 로 바꿀 수 있다.
use std::path::{Path, PathBuf};

fn share_dir() -> PathBuf {
    let home = std::env::var_os("HOME").map_or_else(|| PathBuf::from("."), PathBuf::from);
    home.join(".local/share")
}

pub fn data_dir() -> PathBuf {
    std::env::var_os("TL_DATA_DIR").map_or_else(|| share_dir().join("lurkx"), PathBuf::from)
}

/// 이름을 lurkx 로 바꾸기 전에 쓰던 폴더
fn old_data_dir() -> PathBuf {
    share_dir().join("tl")
}

/// Chrome 프로필의 SingletonLock(대상이 "호스트-pid" 인 심볼릭 링크)이 살아 있는 프로세스를 가리키면 그 pid
fn lock_owner(profile_dir: &Path) -> Option<i32> {
    let target = std::fs::read_link(profile_dir.join("SingletonLock")).ok()?;
    let target = target.to_string_lossy();
    let pid: i32 = target[target.rfind('-')? + 1..].parse().ok().filter(|&p| p > 0)?;
    // 신호는 보내지 않고 살아 있는지만 본다. EPERM: 살아 있지만 다른 사용자의 프로세스
    let alive =
        unsafe { libc::kill(pid, 0) } == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM);
    alive.then_some(pid)
}

/// 옛 폴더(tl)가 남아 있고 새 폴더가 없으면 통째로 옮긴다 (로그인 세션을 잃지 않게). 옮겼으면 true.
/// 폴더를 직접 지정했으면(TL_DATA_DIR, TL_PROFILE_DIR) 옮기지 않는다.
/// 옛 프로필을 Chrome 이 쓰고 있으면(다른 터미널에서 실행 중) 멈춘다: 빈 새 폴더로 시작하면 로그인이 풀린다.
/// 비정상 종료로 남은 잠금은 무시한다.
pub fn migrate_data_dir() -> Result<bool, String> {
    if std::env::var_os("TL_DATA_DIR").is_some() || std::env::var_os("TL_PROFILE_DIR").is_some() {
        return Ok(false);
    }
    migrate(&old_data_dir(), &data_dir())
}

fn migrate(from: &Path, to: &Path) -> Result<bool, String> {
    if to.exists() || !from.exists() {
        return Ok(false);
    }
    if let Some(pid) = lock_owner(&from.join("chrome-profile")) {
        return Err(format!(
            "an older lurkx is still running with {} (Chrome pid {pid}). Quit it and run again to move your login to the new folder",
            from.display()
        ));
    }
    std::fs::rename(from, to).map_err(|e| format!("cannot move {} to {}: {e}", from.display(), to.display()))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lurkx-paths-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn moves_old_folder_when_new_is_missing() {
        let root = temp("move");
        let (from, to) = (root.join("tl"), root.join("lurkx"));
        std::fs::create_dir_all(from.join("chrome-profile")).unwrap();
        std::fs::write(from.join("welcome-seen"), "").unwrap();
        assert_eq!(migrate(&from, &to), Ok(true));
        assert!(to.join("welcome-seen").exists() && !from.exists());
        // 이미 옮겼으면 아무것도 하지 않는다
        assert_eq!(migrate(&from, &to), Ok(false));
    }

    #[test]
    fn keeps_both_when_new_exists() {
        let root = temp("both");
        let (from, to) = (root.join("tl"), root.join("lurkx"));
        std::fs::create_dir_all(&from).unwrap();
        std::fs::create_dir_all(&to).unwrap();
        assert_eq!(migrate(&from, &to), Ok(false));
        assert!(from.exists());
    }

    #[test]
    fn stops_while_old_chrome_is_running() {
        let root = temp("lock");
        let (from, to) = (root.join("tl"), root.join("lurkx"));
        let profile = from.join("chrome-profile");
        std::fs::create_dir_all(&profile).unwrap();
        // 지금 이 프로세스가 잠금을 가진 것처럼
        std::os::unix::fs::symlink(format!("host-{}", std::process::id()), profile.join("SingletonLock")).unwrap();
        let error = migrate(&from, &to).unwrap_err();
        assert!(error.contains("older lurkx is still running"), "{error}");
        assert!(from.exists() && !to.exists());
    }

    #[test]
    fn ignores_stale_lock() {
        let root = temp("stale");
        let (from, to) = (root.join("tl"), root.join("lurkx"));
        let profile = from.join("chrome-profile");
        std::fs::create_dir_all(&profile).unwrap();
        // 없는 pid (pid_max 보다 크다)
        std::os::unix::fs::symlink("host-99999999", profile.join("SingletonLock")).unwrap();
        assert_eq!(migrate(&from, &to), Ok(true));
    }
}
