use serde_json::{json, Value};
use std::path::Path;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::time::timeout;

#[derive(Debug, Clone, Default)]
pub struct BalloonGuestStats {
    pub total_bytes: Option<u64>,
    pub free_bytes: Option<u64>,
    pub available_bytes: Option<u64>,
    pub last_update: Option<i64>,
}

pub struct QmpClient {
    reader: BufReader<tokio::net::unix::OwnedReadHalf>,
    writer: tokio::net::unix::OwnedWriteHalf,
}

impl QmpClient {
    pub async fn connect(sock_path: &Path) -> Result<Self, String> {
        let stream = timeout(Duration::from_secs(2), UnixStream::connect(sock_path))
            .await
            .map_err(|_| "Timed out connecting to QMP socket".to_string())?
            .map_err(|e| format!("Failed to connect to QMP socket: {e}"))?;

        let (read_half, write_half) = stream.into_split();
        let mut client = Self {
            reader: BufReader::new(read_half),
            writer: write_half,
        };

        let greeting = client.read_json_line().await?;
        if greeting.get("QMP").is_none() {
            return Err(format!("Unexpected QMP greeting: {greeting}"));
        }

        client.execute("qmp_capabilities", None).await?;
        Ok(client)
    }

    async fn read_json_line(&mut self) -> Result<Value, String> {
        let mut line = String::new();
        let bytes = timeout(Duration::from_secs(3), self.reader.read_line(&mut line))
            .await
            .map_err(|_| "Timed out reading QMP response".to_string())?
            .map_err(|e| format!("Failed reading QMP socket: {e}"))?;
        if bytes == 0 {
            return Err("QMP socket closed".to_string());
        }
        serde_json::from_str(&line).map_err(|e| format!("Invalid QMP JSON '{line}': {e}"))
    }

    pub async fn execute(&mut self, command: &str, arguments: Option<Value>) -> Result<Value, String> {
        let payload = if let Some(args) = arguments {
            json!({ "execute": command, "arguments": args })
        } else {
            json!({ "execute": command })
        };
        let mut wire = serde_json::to_string(&payload)
            .map_err(|e| format!("Failed to serialize QMP command: {e}"))?;
        wire.push('\n');

        timeout(Duration::from_secs(2), self.writer.write_all(wire.as_bytes()))
            .await
            .map_err(|_| "Timed out writing QMP command".to_string())?
            .map_err(|e| format!("Failed writing QMP command: {e}"))?;

        loop {
            let msg = self.read_json_line().await?;
            if msg.get("event").is_some() {
                continue;
            }
            if let Some(err) = msg.get("error") {
                return Err(format!("QMP error for {command}: {err}"));
            }
            if let Some(ret) = msg.get("return") {
                return Ok(ret.clone());
            }
        }
    }

    pub async fn query_status_running(&mut self) -> Result<bool, String> {
        let ret = self.execute("query-status", None).await?;
        Ok(ret.get("running").and_then(|v| v.as_bool()).unwrap_or(false))
    }

    /// Host thread ids of the vCPUs, in vCPU order
    pub async fn query_vcpu_threads(&mut self) -> Result<Vec<i32>, String> {
        let ret = self.execute("query-cpus-fast", None).await?;
        let mut vcpus: Vec<(i64, i32)> = ret
            .as_array()
            .ok_or_else(|| "Unexpected query-cpus-fast response".to_string())?
            .iter()
            .filter_map(|cpu| {
                let index = cpu.get("cpu-index")?.as_i64()?;
                let thread_id = cpu.get("thread-id")?.as_i64()?;
                Some((index, i32::try_from(thread_id).ok()?))
            })
            .collect();
        vcpus.sort_unstable();
        Ok(vcpus.into_iter().map(|(_, thread_id)| thread_id).collect())
    }

    pub async fn query_balloon(&mut self) -> Result<u64, String> {
        let ret = self.execute("query-balloon", None).await?;
        ret.get("actual")
            .and_then(|v| v.as_u64())
            .ok_or_else(|| "Missing 'actual' in query-balloon response".to_string())
    }

    pub async fn set_balloon(&mut self, bytes: u64) -> Result<(), String> {
        self.execute("balloon", Some(json!({ "value": bytes })))
            .await
            .map(|_| ())
    }

    pub async fn query_balloon_stats(&mut self) -> Result<BalloonGuestStats, String> {
        let ret = self
            .execute(
                "qom-get",
                Some(json!({
                    "path": "/machine/peripheral/balloon0",
                    "property": "guest-stats"
                })),
            )
            .await?;
        let stats = ret.get("stats");
        let last_update = ret.get("last-update").and_then(|v| v.as_i64());
        let get_u64 = |key: &str| -> Option<u64> {
            let v = stats?.get(key)?.as_i64()?;
            if v >= 0 { Some(v as u64) } else { None }
        };
        Ok(BalloonGuestStats {
            total_bytes: get_u64("stat-total-memory"),
            free_bytes: get_u64("stat-free-memory"),
            available_bytes: get_u64("stat-available-memory"),
            last_update,
        })
    }

    pub async fn block_resize(&mut self, device: &str, size_bytes: u64) -> Result<(), String> {
        self.execute(
            "block_resize",
            Some(json!({ "device": device, "size": size_bytes })),
        )
        .await
        .map(|_| ())
    }

    pub async fn system_powerdown(&mut self) -> Result<(), String> {
        self.execute("system_powerdown", None).await.map(|_| ())
    }

    pub async fn system_reset(&mut self) -> Result<(), String> {
        self.execute("system_reset", None).await.map(|_| ())
    }

    pub async fn stop(&mut self) -> Result<(), String> {
        self.execute("stop", None).await.map(|_| ())
    }

    pub async fn cont(&mut self) -> Result<(), String> {
        self.execute("cont", None).await.map(|_| ())
    }

    pub async fn human_monitor_command(&mut self, cmd: &str) -> Result<String, String> {
        let ret = self
            .execute("human-monitor-command", Some(json!({ "command-line": cmd })))
            .await?;
        Ok(ret.as_str().unwrap_or_default().to_string())
    }

    pub async fn device_add_usb(
        &mut self,
        id: &str,
        vendor_id: u16,
        product_id: u16,
        hostbus: u8,
        hostaddr: u8,
    ) -> Result<(), String> {
        self.execute(
            "device_add",
            Some(json!({
                "driver": "usb-host",
                "id": id,
                "vendorid": vendor_id,
                "productid": product_id,
                "hostbus": hostbus,
                "hostaddr": hostaddr
            })),
        )
        .await
        .map(|_| ())
    }

    pub async fn device_del(&mut self, id: &str) -> Result<(), String> {
        self.execute("device_del", Some(json!({ "id": id })))
            .await
            .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};
    use tokio::net::UnixListener;

    #[tokio::test]
    async fn qmp_client_roundtrip_skips_events() {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let sock = std::env::temp_dir().join(format!("winboat-qmp-{nonce}.sock"));
        let _ = std::fs::remove_file(&sock);
        let listener = UnixListener::bind(&sock).unwrap();

        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let (read_h, mut write_h) = stream.into_split();
            let mut reader = BufReader::new(read_h);
            write_h
                .write_all(b"{\"QMP\":{\"version\":{\"qemu\":{\"micro\":0,\"minor\":0,\"major\":9}},\"capabilities\":[]}}\n")
                .await
                .unwrap();

            let mut line = String::new();
            reader.read_line(&mut line).await.unwrap();
            assert!(line.contains("qmp_capabilities"));
            write_h.write_all(b"{\"return\":{}}\n").await.unwrap();

            line.clear();
            reader.read_line(&mut line).await.unwrap();
            assert!(line.contains("query-status"));
            write_h
                .write_all(b"{\"event\":\"RESUME\"}\n{\"return\":{\"running\":true,\"status\":\"running\"}}\n")
                .await
                .unwrap();

            line.clear();
            reader.read_line(&mut line).await.unwrap();
            assert!(line.contains("query-balloon"));
            write_h
                .write_all(b"{\"return\":{\"actual\":6442450944}}\n")
                .await
                .unwrap();

            line.clear();
            reader.read_line(&mut line).await.unwrap();
            assert!(line.contains("qom-get"));
            write_h
                .write_all(b"{\"return\":{\"last-update\":123,\"stats\":{\"stat-total-memory\":12884901888,\"stat-free-memory\":4294967296,\"stat-available-memory\":5368709120}}}\n")
                .await
                .unwrap();

            line.clear();
            reader.read_line(&mut line).await.unwrap();
            assert!(line.contains("query-cpus-fast"));
            write_h
                .write_all(b"{\"return\":[{\"cpu-index\":1,\"thread-id\":41},{\"cpu-index\":0,\"thread-id\":40}]}\n")
                .await
                .unwrap();
        });

        let mut client = QmpClient::connect(&sock).await.unwrap();
        assert!(client.query_status_running().await.unwrap());
        assert_eq!(client.query_balloon().await.unwrap(), 6_442_450_944);
        let stats = client.query_balloon_stats().await.unwrap();
        assert_eq!(stats.available_bytes, Some(5_368_709_120));
        assert_eq!(stats.free_bytes, Some(4_294_967_296));
        assert_eq!(client.query_vcpu_threads().await.unwrap(), vec![40, 41]);
        server.await.unwrap();
        let _ = std::fs::remove_file(&sock);
    }
}
