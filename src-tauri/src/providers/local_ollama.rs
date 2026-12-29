//! Session-only workaround for Windows excluding the default Ollama port.
use crate::models::{AiConfig, LlmProviderKind};
use std::process::Child;

fn default_endpoint(url: &str) -> bool {
    matches!(
        url.trim().trim_end_matches('/'),
        "http://127.0.0.1:11434" | "http://localhost:11434"
    )
}

fn eligible(ai: &AiConfig) -> bool {
    ai.enabled && ai.provider == LlmProviderKind::Ollama && default_endpoint(&ai.ollama_url)
}

struct Server {
    child: Child,
    url: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        // Only the process launched by this instance belongs to O!o!.
        if self.child.kill().is_ok() {
            let _ = self.child.wait();
        }
    }
}

#[derive(Default)]
pub struct LocalOllama {
    server: Option<Server>,
}

impl LocalOllama {
    pub fn configure(&mut self, ai: &AiConfig) {
        if !eligible(ai) {
            self.server = None;
            return;
        }
        #[cfg(windows)]
        if self.running().is_none() && default_port_blocked() {
            match start_server() {
                Ok(server) => self.server = Some(server),
                Err(err) => eprintln!("Could not start local Ollama: {err}"),
            }
        }
    }

    fn running(&mut self) -> Option<&Server> {
        if !matches!(self.server.as_mut()?.child.try_wait(), Ok(None)) {
            self.server = None;
        }
        self.server.as_ref()
    }

    // Resolve only in the request copy. Never write a temporary port to disk.
    pub fn resolve(&mut self, url: &mut String) {
        if default_endpoint(url) {
            if let Some(server) = self.running() {
                url.clone_from(&server.url);
            }
        }
    }
}

#[cfg(windows)]
fn default_port_blocked() -> bool {
    use std::io::ErrorKind;
    use std::net::{SocketAddr, TcpListener, TcpStream};
    let addr = SocketAddr::from(([127, 0, 0, 1], 11434));
    // An exclusive listener can also cause WSAEACCES. Respect existing servers.
    TcpListener::bind(addr).is_err_and(|e| e.kind() == ErrorKind::PermissionDenied)
        && TcpStream::connect_timeout(&addr, std::time::Duration::from_millis(150)).is_err()
}

#[cfg(windows)]
fn start_server() -> std::io::Result<Server> {
    use std::net::TcpListener;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

    let exe = dirs::data_local_dir()
        .ok_or(std::io::ErrorKind::NotFound)?
        .join("Programs/Ollama/ollama.exe");
    let addr = TcpListener::bind("127.0.0.1:0")?.local_addr()?;
    let child = Command::new(exe)
        .arg("serve")
        .env("OLLAMA_HOST", addr.to_string())
        .env("OLLAMA_NOPRUNE", "1")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    Ok(Server {
        child,
        url: format!("http://{addr}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_is_limited_to_enabled_local_ollama_on_the_default_port() {
        let mut ai = AiConfig {
            enabled: true,
            ..AiConfig::default()
        };
        assert!(eligible(&ai));
        ai.enabled = false;
        assert!(!eligible(&ai));
        ai.enabled = true;
        ai.provider = LlmProviderKind::OpenaiCompatible;
        assert!(!eligible(&ai));
        assert!(default_endpoint("http://localhost:11434/"));
        for url in [
            "http://127.0.0.1:21434",
            "http://localhost:11434/proxy",
            "http://localhost.example.com:11434",
            "https://127.0.0.1:11434",
        ] {
            assert!(!default_endpoint(url));
        }
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "Requires an excluded port 11434, local Ollama and the default chat model"]
    async fn windows_ollama_session() {
        let mut ai = AiConfig {
            enabled: true,
            ..AiConfig::default()
        };
        let mut service = LocalOllama::default();
        service.configure(&ai);
        let mut request = ai.clone();
        service.resolve(&mut request.ollama_url);
        assert!(default_endpoint(&ai.ollama_url));
        assert_ne!(request.ollama_url, ai.ollama_url);
        let addr = request.ollama_url.strip_prefix("http://127.0.0.1:").unwrap();
        let port: u16 = addr.parse().unwrap();
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
        let models = super::super::llm::fetch_ollama_models(&request.ollama_url)
            .await
            .unwrap();
        assert!(models.contains(&request.ollama_model));
        let result = super::super::llm::test_llm_connection(&request, None).await;
        assert!(result.ok, "{}", result.message);
        ai.enabled = false;
        service.configure(&ai);
        assert!(service.running().is_none());
        assert!(std::net::TcpListener::bind(("127.0.0.1", port)).is_ok());
        println!("Verified model discovery, chat and shutdown on local port {port}");
    }
}
