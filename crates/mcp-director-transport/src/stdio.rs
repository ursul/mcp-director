use crate::traits::Transport;
use async_trait::async_trait;
use mcp_director_shared::error::Result;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tracing::{debug, info};

#[derive(Default)]
pub struct StdioTransport {
    // In the future, there might be a reference to the router here
}

impl StdioTransport {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn run_loop<F, Fut>(&self, handler: F) -> Result<()>
    where
        F: Fn(String) -> Fut + Send + Sync,
        Fut: std::future::Future<Output = Option<String>> + Send,
    {
        let stdin = tokio::io::stdin();
        let stdout = tokio::io::stdout();
        self.run_loop_with_io(stdin, stdout, handler).await
    }

    pub async fn run_loop_with_io<R, W, F, Fut>(
        &self,
        reader: R,
        mut writer: W,
        handler: F,
    ) -> Result<()>
    where
        R: tokio::io::AsyncRead + Unpin + Send,
        W: tokio::io::AsyncWrite + Unpin + Send,
        F: Fn(String) -> Fut + Send + Sync,
        Fut: std::future::Future<Output = Option<String>> + Send,
    {
        let mut reader = BufReader::new(reader).lines();

        info!("STDIO transport loop started");

        loop {
            tokio::select! {
                line = reader.next_line() => {
                    match line? {
                        Some(line) => {
                            if line.trim().is_empty() {
                                continue;
                            }
                            debug!("<- {}", line);
                            if let Some(response) = handler(line).await {
                                debug!("-> {}", response);
                                writer.write_all(response.as_bytes()).await?;
                                writer.write_all(b"\n").await?;
                                writer.flush().await?;
                            }
                        }
                        None => break,
                    }
                }
                _ = tokio::signal::ctrl_c() => {
                    info!("STDIO transport received shutdown signal");
                    break;
                }
            }
        }

        info!("STDIO transport loop stopped");
        Ok(())
    }
}

#[async_trait]
impl Transport for StdioTransport {
    async fn start(&self) -> Result<()> {
        // In MVP, we run the loop in main, so this can be empty
        Ok(())
    }

    async fn stop(&self) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[tokio::test]
    async fn test_stdio_run_loop() {
        let transport = StdioTransport::new();
        let input = "hello\n\nworld\n";
        let reader = Cursor::new(input);
        let mut writer = Vec::new();

        transport
            .run_loop_with_io(reader, &mut writer, |line| async move {
                if line == "hello" {
                    Some("hi".to_string())
                } else {
                    Some(format!("echo: {}", line))
                }
            })
            .await
            .unwrap();

        let output = String::from_utf8(writer).unwrap();
        assert_eq!(output, "hi\necho: world\n");
    }

    #[tokio::test]
    async fn test_stdio_empty_line() {
        let transport = StdioTransport::new();
        let input = "\n  \n";
        let reader = Cursor::new(input);
        let mut writer = Vec::new();

        transport
            .run_loop_with_io(reader, &mut writer, |_| async move {
                Some("should not happen".to_string())
            })
            .await
            .unwrap();

        assert!(writer.is_empty());
    }

    #[tokio::test]
    async fn test_stdio_transport_trait() {
        let transport = StdioTransport::new();
        transport.start().await.unwrap();
        transport.stop().await.unwrap();
    }
}
