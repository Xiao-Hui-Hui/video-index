use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Output, Stdio};
use std::time::{Duration, Instant};

/// 程序根目录：发布态取可执行文件所在目录，开发态取项目根目录。
pub fn app_root() -> PathBuf {
    #[cfg(debug_assertions)]
    {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("src-tauri 应有上级目录")
            .to_path_buf()
    }
    #[cfg(not(debug_assertions))]
    {
        std::env::current_exe()
            .expect("无法定位可执行文件")
            .parent()
            .expect("可执行文件应有上级目录")
            .to_path_buf()
    }
}

/// 本地数据目录：`<程序目录>/data`，随程序整体迁移。
pub fn data_dir() -> PathBuf {
    let dir = app_root().join("data");
    if !dir.exists() {
        let _ = std::fs::create_dir_all(&dir);
    }
    dir
}

pub fn db_path() -> PathBuf {
    data_dir().join("video-index.db")
}

/// 用户设置文件，与数据库同在 data 目录，随程序迁移。
pub fn settings_path() -> PathBuf {
    data_dir().join("settings.json")
}

/// 抽帧缓存目录：`<程序目录>/data/previews`。
#[allow(dead_code)] // 抽帧模块（下一阶段）使用
pub fn preview_dir() -> PathBuf {
    let dir = data_dir().join("previews");
    if !dir.exists() {
        let _ = std::fs::create_dir_all(&dir);
    }
    dir
}

/// 查找 ffmpeg / ffprobe：优先 `<程序目录>/tools/`，其次 PATH。
pub fn find_tool(name: &str) -> Option<PathBuf> {
    let local = app_root().join("tools").join(format!("{name}.exe"));
    if local.exists() {
        return Some(local);
    }
    which(name)
}

/// 构造不弹出控制台窗口的子进程命令。
///
/// Windows 上 ffmpeg / ffprobe 是控制台程序，直接 spawn 会闪一个 cmd 窗口；
/// 抽帧时每个视频调用 8 次，视觉上就是连续闪 8 下。
pub fn hidden_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// 带超时执行子进程，只关心退出状态，丢弃输出。
///
/// ffmpeg 处理损坏文件、不可达的网络路径或异常封装的视频时可能长时间不返回，
/// 没有超时会把抽帧队列堵死，这里超时后强杀进程并返回 None。
pub fn status_with_timeout(cmd: &mut Command, timeout: Duration) -> Option<ExitStatus> {
    cmd.stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = cmd.spawn().ok()?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) => {
                if started.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => {
                let _ = child.kill();
                return None;
            }
        }
    }
}

/// 带超时执行子进程并捕获 stdout，用于 ffprobe 这类需要读取输出的场景。
pub fn output_with_timeout(cmd: &mut Command, timeout: Duration) -> Option<Output> {
    cmd.stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = cmd.spawn().ok()?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return child.wait_with_output().ok(),
            Ok(None) => {
                if started.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => {
                let _ = child.kill();
                return None;
            }
        }
    }
}

fn which(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(format!("{name}.exe"));
        if candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

/// 路径规范化键：统一分隔符、剥离 `\\?\` 前缀、小写化，用于跨大小写去重。
pub fn norm_key(raw: &str) -> String {
    let slashed = raw.replace('/', "\\");
    let stripped = slashed.strip_prefix(r"\\?\").unwrap_or(&slashed);
    stripped.to_lowercase()
}

pub fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string())
}

/// 支持的视频扩展名（小写）。
pub const VIDEO_EXTS: &[&str] = &[
    "mp4", "mkv", "avi", "mov", "wmv", "flv", "webm", "m4v", "ts", "m2ts", "mpg", "mpeg", "rmvb",
    "rm", "3gp", "vob",
];

pub fn is_video(path: &Path) -> bool {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .map(|e| VIDEO_EXTS.contains(&e.as_str()))
        .unwrap_or(false)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// 卡死的子进程必须被强杀，否则抽帧队列会永久阻塞。
    #[test]
    fn timeout_kills_hung_process() {
        let mut cmd = hidden_command("powershell");
        cmd.args(["-NoProfile", "-Command", "Start-Sleep -Seconds 10"]);

        let started = Instant::now();
        let result = status_with_timeout(&mut cmd, Duration::from_secs(1));
        let elapsed = started.elapsed();

        assert!(result.is_none(), "超时的子进程应返回 None");
        assert!(elapsed < Duration::from_secs(6), "应在超时后立即返回，实际 {elapsed:?}");
    }

    /// 正常结束的进程不应被误杀。
    #[test]
    fn fast_process_returns_status() {
        let mut cmd = hidden_command("cmd");
        cmd.args(["/c", "exit 0"]);

        let result = status_with_timeout(&mut cmd, Duration::from_secs(5));

        assert!(result.is_some(), "正常进程应返回退出状态");
        assert!(result.unwrap().success());
    }

    /// 需要读取输出的场景（ffprobe）必须能拿到 stdout。
    #[test]
    fn output_capture_still_works_with_timeout() {
        let mut cmd = hidden_command("cmd");
        cmd.args(["/c", "echo probe-output"]);

        let output = output_with_timeout(&mut cmd, Duration::from_secs(5)).expect("应有输出");

        assert!(output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains("probe-output"));
    }
}
