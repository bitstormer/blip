use std::io::Read;
use std::net::UdpSocket;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::constants::{parse_colo_info, USER_AGENT_BROWSER, VPN_PREFIXES};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TestPhase {
    Idle,
    Ping,
    Download,
    Upload,
    Done,
    Error,
}

impl TestPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            TestPhase::Idle => "idle",
            TestPhase::Ping => "ping",
            TestPhase::Download => "download",
            TestPhase::Upload => "upload",
            TestPhase::Done => "done",
            TestPhase::Error => "error",
        }
    }
}

#[derive(Debug, Clone)]
pub struct RunnerState {
    pub phase: TestPhase,
    pub progress: f64,
    pub status: String,
    pub ping_val: String,
    pub down_val: String,
    pub up_val: String,
    pub live_down_samples: Vec<f64>,
    pub live_up_samples: Vec<f64>,

    pub isp: String,
    pub asn: String,
    pub location: String,
    pub ip: String,
    pub colo_code: String,
    pub colo_display: String,
    pub edge_server: String,
    pub tls_version: String,
    pub iface_summary: String,
    pub iface_type: String,
    pub vpn_name: String,
    pub lan_ip: String,
}

impl Default for RunnerState {
    fn default() -> Self {
        Self {
            phase: TestPhase::Idle,
            progress: 0.0,
            status: "Ready — Press [r] to run speed test".to_string(),
            ping_val: "--".to_string(),
            down_val: "--".to_string(),
            up_val: "--".to_string(),
            live_down_samples: Vec::new(),
            live_up_samples: Vec::new(),
            isp: "Detecting ISP...".to_string(),
            asn: String::new(),
            location: "Detecting location...".to_string(),
            ip: "...".to_string(),
            colo_code: "--".to_string(),
            colo_display: "Detecting...".to_string(),
            edge_server: "speed.cloudflare.com (Anycast)".to_string(),
            tls_version: "TLS 1.3".to_string(),
            iface_summary: "Detecting...".to_string(),
            iface_type: "Unknown".to_string(),
            vpn_name: String::new(),
            lan_ip: "...".to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct TestResult {
    pub ping_ms: f64,
    pub down_mbps: f64,
    pub up_mbps: f64,
    pub actual_down_mb: f64,
    pub actual_up_mb: f64,
}

#[derive(Debug)]
pub enum TestError {
    Cancelled,
    Permission(String),
    Other(String),
}

impl std::fmt::Display for TestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TestError::Cancelled => write!(f, "Test cancelled"),
            TestError::Permission(s) | TestError::Other(s) => write!(f, "{s}"),
        }
    }
}

#[derive(Clone)]
pub struct SpeedTestRunner {
    pub state: Arc<Mutex<RunnerState>>,
    pub cancel_flag: Arc<AtomicBool>,
}

impl Default for SpeedTestRunner {
    fn default() -> Self {
        Self::new()
    }
}

impl SpeedTestRunner {
    pub fn new() -> Self {
        Self {
            state: Arc::new(Mutex::new(RunnerState::default())),
            cancel_flag: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn cancel(&self) {
        self.cancel_flag.store(true, Ordering::Relaxed);
    }

    pub fn reset_cancel(&self) {
        self.cancel_flag.store(false, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel_flag.load(Ordering::Relaxed)
    }

    pub fn snapshot(&self) -> RunnerState {
        self.state.lock().unwrap().clone()
    }

    fn build_agent(timeout_secs: u64) -> ureq::Agent {
        ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(timeout_secs))
            .user_agent(USER_AGENT_BROWSER)
            .build()
    }

    fn apply_browser_headers(req: ureq::Request) -> ureq::Request {
        req.set("Accept", "*/*")
            .set("Accept-Language", "en-US,en;q=0.9")
            .set("Origin", "https://speed.cloudflare.com")
            .set("Referer", "https://speed.cloudflare.com/")
            .set("Cache-Control", "no-cache")
    }

    fn sample_live_rate(
        &self,
        is_upload: bool,
        last_t: Instant,
        last_bytes: u64,
        total_bytes: u64,
        now: Instant,
    ) -> (Instant, u64) {
        let dt = now.duration_since(last_t).as_secs_f64();
        if dt < 0.10 {
            return (last_t, last_bytes);
        }
        let mbps = ((total_bytes - last_bytes) as f64 * 8.0) / (dt * 1_000_000.0);
        let mut st = self.state.lock().unwrap();
        let samples = if is_upload {
            &mut st.live_up_samples
        } else {
            &mut st.live_down_samples
        };
        samples.push(mbps);
        if samples.len() > 64 {
            let drain = samples.len() - 64;
            samples.drain(0..drain);
        }
        (now, total_bytes)
    }

    pub fn fetch_network_meta(&self) {
        let (summary, iface_type, vpn_name, lan_ip) = detect_local_interface();
        {
            let mut st = self.state.lock().unwrap();
            st.iface_summary = summary;
            st.iface_type = iface_type;
            st.vpn_name = vpn_name;
            st.lan_ip = lan_ip;
        }

        let agent = Self::build_agent(8);
        if let Ok(resp) =
            Self::apply_browser_headers(agent.get("https://speed.cloudflare.com/meta")).call()
        {
            if resp.status() == 200 {
                if let Ok(data) = resp.into_json::<serde_json::Value>() {
                    let asn_str = data
                        .get("asn")
                        .and_then(|v| {
                            v.as_u64()
                                .map(|n| format!("AS{n}"))
                                .or_else(|| v.as_str().map(|s| format!("AS{s}")))
                        })
                        .unwrap_or_default();
                    let isp = data
                        .get("asOrganization")
                        .and_then(|v| v.as_str())
                        .filter(|s| !s.is_empty())
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| {
                            if asn_str.is_empty() {
                                "Unknown ISP".to_string()
                            } else {
                                asn_str.clone()
                            }
                        });
                    let loc_parts: Vec<&str> = ["city", "region", "country"]
                        .iter()
                        .filter_map(|k| data.get(*k).and_then(|v| v.as_str()))
                        .filter(|s| !s.is_empty())
                        .collect();
                    let location = if loc_parts.is_empty() {
                        "Unknown Location".to_string()
                    } else {
                        loc_parts.join(", ")
                    };
                    let (colo_code, colo_disp) = parse_colo_info(data.get("colo"));
                    let ip = data
                        .get("clientIp")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Unknown")
                        .to_string();

                    let mut st = self.state.lock().unwrap();
                    st.isp = isp;
                    st.asn = asn_str;
                    st.location = location;
                    st.ip = ip;
                    st.colo_code = colo_code;
                    st.colo_display = colo_disp;
                    st.edge_server = "speed.cloudflare.com (Anycast)".to_string();
                    st.tls_version = "TLS 1.3".to_string();
                    return;
                }
            }
        }

        if let Ok(resp) = agent.get("https://ipinfo.io/json").call() {
            if resp.status() == 200 {
                if let Ok(data) = resp.into_json::<serde_json::Value>() {
                    let org = data
                        .get("org")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Unknown ISP");
                    let (asn_str, isp) = if org.starts_with("AS") && org.contains(' ') {
                        let mut parts = org.splitn(2, ' ');
                        (
                            parts.next().unwrap_or("").to_string(),
                            parts.next().unwrap_or(org).to_string(),
                        )
                    } else {
                        (String::new(), org.to_string())
                    };
                    let loc_parts: Vec<&str> = ["city", "region", "country"]
                        .iter()
                        .filter_map(|k| data.get(*k).and_then(|v| v.as_str()))
                        .filter(|s| !s.is_empty())
                        .collect();
                    let location = if loc_parts.is_empty() {
                        "Unknown".to_string()
                    } else {
                        loc_parts.join(", ")
                    };
                    let (colo_code, colo_disp) =
                        parse_colo_info(Some(&serde_json::Value::String("Fallback".to_string())));
                    let ip = data
                        .get("ip")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Unknown")
                        .to_string();

                    let mut st = self.state.lock().unwrap();
                    st.isp = isp;
                    st.asn = asn_str;
                    st.location = location;
                    st.ip = ip;
                    st.colo_code = colo_code;
                    st.colo_display = colo_disp;
                    st.tls_version = "TLS 1.3".to_string();
                    return;
                }
            }
        }

        let mut st = self.state.lock().unwrap();
        if st.isp == "Detecting ISP..." {
            st.isp = "Unavailable".to_string();
            st.location = "Unknown".to_string();
        }
    }

    pub fn run_test(&self, down_bytes: u64, up_bytes: u64) -> Result<TestResult, TestError> {
        match self.run_cloudflare_test(down_bytes, up_bytes) {
            Ok(res) => Ok(res),
            Err(TestError::Cancelled) => Err(TestError::Cancelled),
            Err(TestError::Permission(_)) => self.run_fallback_test(down_bytes, up_bytes),
            Err(e) => {
                // On HTTP 403 or similar block, try fallback; otherwise propagate or fallback
                if e.to_string().contains("403") {
                    self.run_fallback_test(down_bytes, up_bytes)
                } else {
                    Err(e)
                }
            }
        }
    }

    pub fn run_cloudflare_test(
        &self,
        down_bytes: u64,
        up_bytes: u64,
    ) -> Result<TestResult, TestError> {
        let agent = Self::build_agent(35);
        {
            let mut st = self.state.lock().unwrap();
            st.phase = TestPhase::Ping;
            st.status = "Measuring latency (ping)...".to_string();
            st.progress = 0.12;
            st.edge_server = "speed.cloudflare.com (Anycast)".to_string();
        }

        // Warmup request
        let warm =
            Self::apply_browser_headers(agent.get("https://speed.cloudflare.com/__down?bytes=0"))
                .call()
                .map_err(|e| match e {
                    ureq::Error::Status(403, _) => {
                        TestError::Permission("Cloudflare returned 403".to_string())
                    }
                    ureq::Error::Status(code, _) => TestError::Other(format!("HTTP {code}")),
                    other => TestError::Other(other.to_string()),
                })?;
        let _ = std::io::copy(&mut warm.into_reader(), &mut std::io::sink());

        let mut pings = Vec::with_capacity(4);
        for i in 0..4 {
            if self.is_cancelled() {
                return Err(TestError::Cancelled);
            }
            let t0 = Instant::now();
            let r = Self::apply_browser_headers(
                agent.get("https://speed.cloudflare.com/__down?bytes=0"),
            )
            .call()
            .map_err(|e| TestError::Other(e.to_string()))?;
            let _ = std::io::copy(&mut r.into_reader(), &mut std::io::sink());
            pings.push(t0.elapsed().as_secs_f64() * 1000.0);
            let mut st = self.state.lock().unwrap();
            st.progress = 0.14 + (i as f64 + 1.0) * 0.04;
        }
        pings.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let ping_ms = pings[pings.len() / 2];
        {
            let mut st = self.state.lock().unwrap();
            st.ping_val = format!("{ping_ms:.1}");
        }

        // Download phase
        let down_mb_target = down_bytes as f64 / 1_000_000.0;
        {
            let mut st = self.state.lock().unwrap();
            st.phase = TestPhase::Download;
            st.status = format!("Testing download throughput ({down_mb_target:.0} MB)...");
        }
        let t0 = Instant::now();
        let down_url = format!("https://speed.cloudflare.com/__down?bytes={down_bytes}");
        let resp = Self::apply_browser_headers(agent.get(&down_url))
            .call()
            .map_err(|e| TestError::Other(format!("Download failed: {e}")))?;

        let mut reader = resp.into_reader();
        let mut buf = vec![0u8; 65536];
        let mut received: u64 = 0;
        let mut sample_t = t0;
        let mut sample_bytes: u64 = 0;

        loop {
            if self.is_cancelled() {
                return Err(TestError::Cancelled);
            }
            let n = reader
                .read(&mut buf)
                .map_err(|e| TestError::Other(e.to_string()))?;
            if n == 0 {
                break;
            }
            received += n as u64;
            let now = Instant::now();
            (sample_t, sample_bytes) =
                self.sample_live_rate(false, sample_t, sample_bytes, received, now);
            let elapsed = now.duration_since(t0).as_secs_f64().max(0.001);
            let live_mbps = (received as f64 * 8.0) / (elapsed * 1_000_000.0);
            let frac = (received as f64 / down_bytes as f64).min(1.0);
            let mut st = self.state.lock().unwrap();
            st.down_val = format!("{live_mbps:.2}");
            st.progress = 0.30 + frac * 0.35;
        }
        let down_elapsed = t0.elapsed().as_secs_f64().max(0.001);
        let down_mbps = (received as f64 * 8.0) / (down_elapsed * 1_000_000.0);
        let actual_down_mb = received as f64 / 1_000_000.0;

        // Upload phase
        if self.is_cancelled() {
            return Err(TestError::Cancelled);
        }
        let up_mb_target = up_bytes as f64 / 1_000_000.0;
        {
            let mut st = self.state.lock().unwrap();
            st.phase = TestPhase::Upload;
            st.status = format!("Testing upload throughput ({up_mb_target:.0} MB)...");
        }

        let t0_up = Instant::now();
        let upload_reader = UploadStreamReader::new(up_bytes, self.clone(), t0_up, 0.65, 0.33);
        let up_req = Self::apply_browser_headers(agent.post("https://speed.cloudflare.com/__up"))
            .set("Content-Type", "application/octet-stream")
            .set("Content-Length", &up_bytes.to_string());

        let up_resp = up_req.send(upload_reader).map_err(|e| {
            if self.is_cancelled() {
                TestError::Cancelled
            } else {
                TestError::Other(format!("Upload failed: {e}"))
            }
        })?;
        let _ = std::io::copy(&mut up_resp.into_reader(), &mut std::io::sink());
        let up_elapsed = t0_up.elapsed().as_secs_f64().max(0.001);
        let up_mbps = (up_bytes as f64 * 8.0) / (up_elapsed * 1_000_000.0);
        let actual_up_mb = up_bytes as f64 / 1_000_000.0;

        Ok(TestResult {
            ping_ms,
            down_mbps,
            up_mbps,
            actual_down_mb,
            actual_up_mb,
        })
    }

    pub fn run_fallback_test(
        &self,
        down_bytes: u64,
        up_bytes: u64,
    ) -> Result<TestResult, TestError> {
        let agent = Self::build_agent(35);
        let (colo_code, colo_disp) =
            parse_colo_info(Some(&serde_json::Value::String("HETZNER".to_string())));
        {
            let mut st = self.state.lock().unwrap();
            st.phase = TestPhase::Ping;
            st.status = "Using fallback server (Hetzner) — Ping...".to_string();
            st.colo_code = colo_code;
            st.colo_display = colo_disp;
            st.edge_server = "nbg1-speed.hetzner.com (Fallback)".to_string();
        }

        let mut pings = Vec::with_capacity(4);
        for i in 0..4 {
            if self.is_cancelled() {
                return Err(TestError::Cancelled);
            }
            let t0 = Instant::now();
            let r = agent
                .head("https://nbg1-speed.hetzner.com/100MB.bin")
                .call()
                .map_err(|e| TestError::Other(e.to_string()))?;
            let _ = std::io::copy(&mut r.into_reader(), &mut std::io::sink());
            pings.push(t0.elapsed().as_secs_f64() * 1000.0);
            let mut st = self.state.lock().unwrap();
            st.progress = 0.15 + (i as f64 + 1.0) * 0.04;
        }
        pings.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let ping_ms = pings[pings.len() / 2];

        let target_down = down_bytes.min(100_000_000);
        {
            let mut st = self.state.lock().unwrap();
            st.ping_val = format!("{ping_ms:.1}");
            st.phase = TestPhase::Download;
            st.status = format!(
                "Using fallback server — Testing download ({:.0} MB)...",
                target_down as f64 / 1_000_000.0
            );
        }

        let t0 = Instant::now();
        let resp = agent
            .get("https://nbg1-speed.hetzner.com/100MB.bin")
            .set("Range", &format!("bytes=0-{}", target_down - 1))
            .call()
            .map_err(|e| TestError::Other(e.to_string()))?;

        let mut reader = resp.into_reader();
        let mut buf = vec![0u8; 65536];
        let mut received: u64 = 0;
        let mut sample_t = t0;
        let mut sample_bytes: u64 = 0;

        loop {
            if self.is_cancelled() {
                return Err(TestError::Cancelled);
            }
            let n = reader
                .read(&mut buf)
                .map_err(|e| TestError::Other(e.to_string()))?;
            if n == 0 {
                break;
            }
            received += n as u64;
            let now = Instant::now();
            (sample_t, sample_bytes) =
                self.sample_live_rate(false, sample_t, sample_bytes, received, now);
            let elapsed = now.duration_since(t0).as_secs_f64().max(0.001);
            let live_mbps = (received as f64 * 8.0) / (elapsed * 1_000_000.0);
            let frac = (received as f64 / target_down as f64).min(1.0);
            let mut st = self.state.lock().unwrap();
            st.down_val = format!("{live_mbps:.2}");
            st.progress = 0.32 + frac * 0.50;
        }
        let down_elapsed = t0.elapsed().as_secs_f64().max(0.001);
        let down_mbps = (received as f64 * 8.0) / (down_elapsed * 1_000_000.0);
        let actual_down_mb = received as f64 / 1_000_000.0;

        let target_up = up_bytes.min(15_000_000);
        if self.is_cancelled() {
            return Err(TestError::Cancelled);
        }
        {
            let mut st = self.state.lock().unwrap();
            st.phase = TestPhase::Upload;
            st.status = format!(
                "Using fallback server — Testing upload ({:.0} MB)...",
                target_up as f64 / 1_000_000.0
            );
        }

        let t0_up = Instant::now();
        let upload_reader = UploadStreamReader::new(target_up, self.clone(), t0_up, 0.82, 0.16);
        let up_resp = agent
            .post("https://postman-echo.com/post")
            .set("Content-Type", "application/octet-stream")
            .set("Content-Length", &target_up.to_string())
            .send(upload_reader)
            .map_err(|e| {
                if self.is_cancelled() {
                    TestError::Cancelled
                } else {
                    TestError::Other(e.to_string())
                }
            })?;
        let _ = std::io::copy(&mut up_resp.into_reader(), &mut std::io::sink());
        let up_elapsed = t0_up.elapsed().as_secs_f64().max(0.001);
        let up_mbps = (target_up as f64 * 8.0) / (up_elapsed * 1_000_000.0);
        let actual_up_mb = target_up as f64 / 1_000_000.0;

        Ok(TestResult {
            ping_ms,
            down_mbps,
            up_mbps,
            actual_down_mb,
            actual_up_mb,
        })
    }
}

struct UploadStreamReader {
    total: u64,
    sent: u64,
    runner: SpeedTestRunner,
    t0: Instant,
    sample_t: Instant,
    sample_bytes: u64,
    progress_base: f64,
    progress_span: f64,
}

impl UploadStreamReader {
    fn new(
        total: u64,
        runner: SpeedTestRunner,
        t0: Instant,
        progress_base: f64,
        progress_span: f64,
    ) -> Self {
        Self {
            total,
            sent: 0,
            runner,
            t0,
            sample_t: t0,
            sample_bytes: 0,
            progress_base,
            progress_span,
        }
    }
}

impl Read for UploadStreamReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.runner.is_cancelled() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Interrupted,
                "cancelled",
            ));
        }
        let rem = self.total.saturating_sub(self.sent);
        if rem == 0 {
            return Ok(0);
        }
        let n = (buf.len() as u64).min(rem).min(131072) as usize;
        buf[..n].fill(b'0');
        self.sent += n as u64;

        let now = Instant::now();
        (self.sample_t, self.sample_bytes) =
            self.runner
                .sample_live_rate(true, self.sample_t, self.sample_bytes, self.sent, now);
        let elapsed = now.duration_since(self.t0).as_secs_f64().max(0.001);
        let live_up = (self.sent as f64 * 8.0) / (elapsed * 1_000_000.0);
        let frac = (self.sent as f64 / self.total as f64).min(1.0);
        let mut st = self.runner.state.lock().unwrap();
        st.up_val = format!("{live_up:.2}");
        st.progress = self.progress_base + frac * self.progress_span;
        Ok(n)
    }
}

fn is_vpn_iface(name: &str) -> bool {
    let low = name.to_lowercase();
    VPN_PREFIXES.iter().any(|p| low.starts_with(p))
}

fn classify_physical_iface(iface: &str) -> (String, String) {
    if iface.is_empty() {
        return ("Default Route".to_string(), "Network".to_string());
    }
    let low = iface.to_lowercase();
    if cfg!(target_os = "linux") {
        let wireless_path = format!("/sys/class/net/{iface}/wireless");
        if Path::new(&wireless_path).exists() || low.starts_with("wl") {
            return (format!("Wi-Fi ({iface})"), "Wi-Fi".to_string());
        }
    }
    if cfg!(target_os = "macos") {
        let mut iface_type = if iface == "en0" {
            "Wi-Fi".to_string()
        } else if iface.starts_with("en") {
            "Ethernet".to_string()
        } else {
            "Network".to_string()
        };
        if let Ok(out) = Command::new("networksetup")
            .arg("-listallhardwareports")
            .output()
        {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                let lines: Vec<&str> = text.lines().collect();
                for window in lines.windows(2) {
                    if let Some(port) = window[0].strip_prefix("Hardware Port:") {
                        if let Some(dev) = window[1].strip_prefix("Device:") {
                            if dev.trim() == iface {
                                let p = port.trim();
                                iface_type = if p.contains("Wi-Fi") {
                                    "Wi-Fi".to_string()
                                } else if p.contains("Ethernet") || p.contains("LAN") {
                                    "Ethernet".to_string()
                                } else {
                                    p.to_string()
                                };
                                break;
                            }
                        }
                    }
                }
            }
        }
        return (format!("{iface_type} ({iface})"), iface_type);
    }
    if low.starts_with("en") || low.starts_with("eth") {
        return (format!("Ethernet ({iface})"), "Ethernet".to_string());
    }
    if low.starts_with("wwan") || low.starts_with("rmnet") || low.starts_with("usb") {
        return (format!("Cellular ({iface})"), "Cellular".to_string());
    }
    (iface.to_string(), "Network".to_string())
}

pub fn detect_local_interface() -> (String, String, String, String) {
    let mut lan_ip = "Unavailable".to_string();
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("1.1.1.1:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                lan_ip = addr.ip().to_string();
            }
        }
    }

    let mut default_iface = String::new();
    let mut physical_fallback = String::new();
    let mut active_tunnels: Vec<String> = Vec::new();

    if cfg!(target_os = "linux") {
        if let Ok(content) = std::fs::read_to_string("/proc/net/route") {
            for line in content.lines().skip(1) {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() >= 4 && parts[1] == "00000000" {
                    if let Ok(flags) = u32::from_str_radix(parts[3], 16) {
                        if flags & 2 != 0 {
                            let cand = parts[0];
                            if default_iface.is_empty() {
                                default_iface = cand.to_string();
                            }
                            if !is_vpn_iface(cand) && physical_fallback.is_empty() {
                                physical_fallback = cand.to_string();
                            }
                        }
                    }
                }
            }
        }
        if default_iface.is_empty() {
            if let Ok(out) = Command::new("ip")
                .args(["route", "get", "1.1.1.1"])
                .output()
            {
                let text = String::from_utf8_lossy(&out.stdout);
                let words: Vec<&str> = text.split_whitespace().collect();
                for w in words.windows(2) {
                    if w[0] == "dev" {
                        default_iface = w[1].to_string();
                        break;
                    }
                }
            }
        }
        if let Ok(entries) = std::fs::read_dir("/sys/class/net") {
            let mut names: Vec<String> = entries
                .flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .collect();
            names.sort();
            for net_if in names {
                if net_if == "lo" {
                    continue;
                }
                let state_path = format!("/sys/class/net/{net_if}/operstate");
                let state = std::fs::read_to_string(state_path)
                    .map(|s| s.trim().to_string())
                    .unwrap_or_else(|_| "unknown".to_string());
                if is_vpn_iface(&net_if) {
                    if state == "up" || state == "unknown" {
                        active_tunnels.push(net_if);
                    }
                } else if physical_fallback.is_empty() && state == "up" {
                    physical_fallback = net_if;
                }
            }
        }
    } else if cfg!(target_os = "macos") {
        if let Ok(out) = Command::new("route")
            .args(["-n", "get", "1.1.1.1"])
            .output()
        {
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines() {
                if let Some(rest) = line.trim().strip_prefix("interface:") {
                    default_iface = rest.trim().to_string();
                    break;
                }
            }
        }
        if let Ok(out) = Command::new("ifconfig").output() {
            let text = String::from_utf8_lossy(&out.stdout);
            let mut cur_if = String::new();
            for line in text.lines() {
                if !line.is_empty() && !line.starts_with(char::is_whitespace) {
                    if let Some((name, _)) = line.split_once(':') {
                        cur_if = name.to_string();
                    }
                } else if !cur_if.is_empty()
                    && line.contains("inet ")
                    && !line.contains("127.0.0.1")
                {
                    if is_vpn_iface(&cur_if) {
                        if !active_tunnels.contains(&cur_if) {
                            active_tunnels.push(cur_if.clone());
                        }
                    } else if physical_fallback.is_empty() && cur_if.starts_with("en") {
                        physical_fallback = cur_if.clone();
                    }
                }
            }
        }
    }

    let mut vpn_name = String::new();
    let mut phys_iface = default_iface.clone();
    if is_vpn_iface(&default_iface) {
        vpn_name = default_iface;
        phys_iface = physical_fallback;
    } else if !active_tunnels.is_empty() {
        vpn_name = active_tunnels[0].clone();
    }

    let (iface_summary, iface_type) = if !phys_iface.is_empty() {
        classify_physical_iface(&phys_iface)
    } else if !vpn_name.is_empty() {
        ("Tunnel Route".to_string(), "Tunnel".to_string())
    } else {
        ("Default Route".to_string(), "Network".to_string())
    };

    (iface_summary, iface_type, vpn_name, lan_ip)
}
