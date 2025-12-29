use notify::{RecursiveMode, Result, Watcher};
use std::path::Path;
use tokio::sync::mpsc;
use tracing::{error, info};

pub struct ConfigWatcher {
    _watcher: notify::RecommendedWatcher,
}

impl ConfigWatcher {
    pub fn new<F>(path: &Path, mut callback: F) -> Result<Self>
    where
        F: FnMut() + Send + 'static,
    {
        let (tx, mut rx) = mpsc::channel(1);

        let mut watcher =
            notify::recommended_watcher(move |res: Result<notify::Event>| match res {
                Ok(event) => {
                    if event.kind.is_modify() {
                        let _ = tx.blocking_send(());
                    }
                }
                Err(e) => error!("watch error: {:?}", e),
            })?;

        watcher.watch(path, RecursiveMode::NonRecursive)?;

        tokio::spawn(async move {
            while rx.recv().await.is_some() {
                info!("Config file changed, reloading...");
                callback();
            }
        });

        Ok(Self { _watcher: watcher })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;
    use std::sync::{Arc, Mutex};
    use tokio::time::{sleep, Duration};

    #[tokio::test]
    async fn test_config_watcher() {
        let temp_dir = std::env::temp_dir();
        let file_path = temp_dir.join(format!("config_{}.yaml", uuid::Uuid::new_v4()));
        {
            let mut file = File::create(&file_path).unwrap();
            writeln!(file, "initial content").unwrap();
        }

        let called = Arc::new(Mutex::new(false));
        let called_clone = called.clone();

        let _watcher = ConfigWatcher::new(&file_path, move || {
            let mut val = called_clone.lock().unwrap();
            *val = true;
        })
        .unwrap();

        sleep(Duration::from_millis(200)).await;

        {
            let mut file = File::options().append(true).open(&file_path).unwrap();
            writeln!(file, "modified content").unwrap();
            file.flush().unwrap();
            file.sync_all().unwrap();
        }

        let mut success = false;
        for _ in 0..20 {
            sleep(Duration::from_millis(100)).await;
            if *called.lock().unwrap() {
                success = true;
                break;
            }
        }

        let _ = std::fs::remove_file(&file_path);
        assert!(success, "Callback was not called after file modification");
    }
}
