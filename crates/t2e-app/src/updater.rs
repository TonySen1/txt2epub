//! 更新检测：读取 GitHub Releases 的最新稳定版，与当前编译版本比较。
//!
//! 只做检测，不自动下载或安装。检测到新版本时给出可点击的提示，
//! 点击后由系统浏览器打开发布页，由用户自行下载便携版 exe。

use semver::Version;
use std::time::Duration;

/// 发布仓库（与 Cargo.toml 的 repository 保持一致）。
pub const REPOSITORY: &str = "TonySen1/txt2epub";
/// 当前编译版本，来自 Cargo.toml。
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
/// 当前渠道下匹配的发布附件文件名。
pub const ASSET_NAME: &str = "t2e-app.exe";

fn releases_endpoint() -> String {
    format!("https://api.github.com/repos/{REPOSITORY}/releases/latest")
}
const REQUEST_TIMEOUT: Duration = Duration::from_secs(8);
/// 启动后的静默检查延迟，避免和首屏渲染抢时间。
pub const STARTUP_DELAY: Duration = Duration::from_secs(6);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// 远端存在更新的稳定版，且带有当前平台的附件
    Available { version: String, url: String },
    /// 已经是最新（或远端更新的是预发布版本）
    UpToDate,
    /// 有新版本，但还没有当前平台可用的附件
    NoAsset,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckError {
    /// 网络错误、超时或 DNS 失败
    Network(String),
    /// GitHub API 限流
    RateLimited,
    /// 非 2xx 的 HTTP 状态码
    Http(u16),
    /// 响应不是预期的 JSON 结构
    Invalid,
}

impl CheckError {
    /// 给界面显示的一句话说明。
    pub fn message(&self) -> String {
        match self {
            CheckError::Network(_) => "网络不可用，稍后可重试".to_string(),
            CheckError::RateLimited => "请求过于频繁，稍后再试".to_string(),
            CheckError::Http(code) => format!("更新服务返回 {code}"),
            CheckError::Invalid => "更新信息格式异常".to_string(),
        }
    }
}

/// 发布信息（只看本渠道需要的字段）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub tag: String,
    pub url: String,
    pub prerelease: bool,
    pub draft: bool,
    pub assets: Vec<String>,
}

/// 把标签解析成版本号，允许带 v/V 前缀。
pub fn parse_tag(tag: &str) -> Option<Version> {
    let trimmed = tag.trim();
    let stripped = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    Version::parse(stripped).ok()
}

/// 远端标签是否比当前版本严格更新，且不是预发布版本。
pub fn is_newer(tag: &str, current: &str) -> bool {
    let Some(remote) = parse_tag(tag) else {
        return false;
    };
    let Ok(local) = Version::parse(current.trim()) else {
        return false;
    };
    if !remote.pre.is_empty() {
        return false;
    }
    remote > local
}

/// 纯函数：根据远端发布判断结果。
pub fn evaluate(release: &ReleaseInfo, current: &str) -> Outcome {
    if release.draft || release.prerelease {
        return Outcome::UpToDate;
    }
    if !is_newer(&release.tag, current) {
        return Outcome::UpToDate;
    }
    let has_asset = release
        .assets
        .iter()
        .any(|name| name.eq_ignore_ascii_case(ASSET_NAME));
    if !has_asset {
        return Outcome::NoAsset;
    }
    let version = release
        .tag
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_string();
    Outcome::Available { version, url: release.url.clone() }
}

/// 解析 `/releases/latest` 的 JSON。
pub fn parse_release(json: &str) -> Result<ReleaseInfo, CheckError> {
    let value: serde_json::Value = serde_json::from_str(json).map_err(|_| CheckError::Invalid)?;
    let tag = value
        .get("tag_name")
        .and_then(|v| v.as_str())
        .ok_or(CheckError::Invalid)?
        .to_string();
    let url = value
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string();
    let prerelease = value.get("prerelease").and_then(|v| v.as_bool()).unwrap_or(false);
    let draft = value.get("draft").and_then(|v| v.as_bool()).unwrap_or(false);
    let assets = value
        .get("assets")
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.get("name").and_then(|v| v.as_str()).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    Ok(ReleaseInfo { tag, url, prerelease, draft, assets })
}

/// 用给定 Agent 与地址做一次检查（地址可注入，便于测试）。
pub fn check_with(agent: &ureq::Agent, endpoint: &str, current: &str) -> Result<Outcome, CheckError> {
    let result = agent
        .get(endpoint)
        .header("User-Agent", &format!("t2e-app/{current}"))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .call();

    let mut response = match result {
        Ok(response) => response,
        Err(ureq::Error::StatusCode(403)) | Err(ureq::Error::StatusCode(429)) => {
            return Err(CheckError::RateLimited);
        }
        Err(ureq::Error::StatusCode(code)) => return Err(CheckError::Http(code)),
        Err(other) => return Err(CheckError::Network(other.to_string())),
    };

    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|_| CheckError::Network("读取响应失败".to_string()))?;
    if body.len() > 512 * 1024 {
        return Err(CheckError::Invalid);
    }
    let release = parse_release(&body)?;
    Ok(evaluate(&release, current))
}

/// 在后台线程执行检测；`delay` 为 `None` 表示立即执行。
pub fn spawn_check(
    current: &str,
    delay: Option<Duration>,
    done: impl FnOnce(Result<Outcome, CheckError>) + Send + 'static,
) {
    let current = current.to_string();
    std::thread::spawn(move || {
        if let Some(delay) = delay {
            std::thread::sleep(delay);
        }
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(REQUEST_TIMEOUT))
            .build()
            .into();
        let endpoint = releases_endpoint();
        done(check_with(&agent, &endpoint, &current));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn release_json(tag: &str, prerelease: bool, asset: Option<&str>) -> String {
        let assets = match asset {
            Some(name) => format!("[{{\"name\":\"{name}\"}}]"),
            None => "[]".to_string(),
        };
        format!(
            "{{\"tag_name\":\"{tag}\",\"html_url\":\"https://github.com/TonySen1/txt2epub/releases/tag/{tag}\",\"prerelease\":{prerelease},\"draft\":false,\"assets\":{assets}}}"
        )
    }

    /// 起一个只应答一次的本地 HTTP 服务，返回其地址。
    fn serve_once(status: &str, body: String) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let status = status.to_string();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buffer = [0u8; 4096];
                let _ = stream.read(&mut buffer);
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        format!("http://{addr}/releases/latest")
    }

    fn local_agent() -> ureq::Agent {
        ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_millis(800)))
            .build()
            .into()
    }

    #[test]
    fn compares_versions_strictly() {
        assert!(is_newer("v0.2.0", "0.1.2"));
        assert!(is_newer("0.1.10", "0.1.9"));
        assert!(!is_newer("v0.1.2", "0.1.2"));
        assert!(!is_newer("v0.1.1", "0.1.2"));
        assert!(!is_newer("v0.2.0-beta.1", "0.1.2"));
        assert!(!is_newer("nightly", "0.1.2"));
        assert!(!is_newer("v0.2.0", "not-a-version"));
    }

    #[test]
    fn evaluate_requires_newer_stable_release_with_asset() {
        let base = ReleaseInfo {
            tag: "v0.2.0".to_string(),
            url: "https://example.invalid/release".to_string(),
            prerelease: false,
            draft: false,
            assets: vec!["t2e-app.exe".to_string()],
        };
        assert_eq!(
            evaluate(&base, "0.1.2"),
            Outcome::Available { version: "0.2.0".to_string(), url: base.url.clone() }
        );
        assert_eq!(evaluate(&base, "0.2.0"), Outcome::UpToDate);
        assert_eq!(evaluate(&base, "0.3.0"), Outcome::UpToDate);

        let prerelease = ReleaseInfo { prerelease: true, ..base.clone() };
        assert_eq!(evaluate(&prerelease, "0.1.2"), Outcome::UpToDate);

        let no_asset = ReleaseInfo { assets: vec!["other.zip".to_string()], ..base.clone() };
        assert_eq!(evaluate(&no_asset, "0.1.2"), Outcome::NoAsset);
    }

    #[test]
    fn parse_release_rejects_garbage() {
        assert_eq!(parse_release("not json"), Err(CheckError::Invalid));
        assert_eq!(parse_release("{}"), Err(CheckError::Invalid));
    }

    #[test]
    fn check_reports_available_update() {
        let url = serve_once("200 OK", release_json("v0.9.0", false, Some("t2e-app.exe")));
        let outcome = check_with(&local_agent(), &url, "0.1.2").expect("check");
        assert_eq!(
            outcome,
            Outcome::Available {
                version: "0.9.0".to_string(),
                url: "https://github.com/TonySen1/txt2epub/releases/tag/v0.9.0".to_string(),
            }
        );
    }

    #[test]
    fn check_reports_up_to_date_for_same_version() {
        let url = serve_once("200 OK", release_json("v0.1.2", false, Some("t2e-app.exe")));
        assert_eq!(check_with(&local_agent(), &url, "0.1.2").expect("check"), Outcome::UpToDate);
    }

    #[test]
    fn check_reports_http_errors() {
        let url = serve_once("500 Internal Server Error", "oops".to_string());
        assert_eq!(check_with(&local_agent(), &url, "0.1.2"), Err(CheckError::Http(500)));

        let url = serve_once("403 Forbidden", "{\"message\":\"rate limit\"}".to_string());
        assert_eq!(check_with(&local_agent(), &url, "0.1.2"), Err(CheckError::RateLimited));
    }

    #[test]
    fn check_reports_network_failure_when_offline() {
        // 绑定后立即释放，得到一个必然拒绝连接的地址
        let addr = {
            let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
            listener.local_addr().expect("addr")
        };
        let url = format!("http://{addr}/releases/latest");
        let result = check_with(&local_agent(), &url, "0.1.2");
        assert!(matches!(result, Err(CheckError::Network(_))), "expected network error, got {result:?}");
    }
}