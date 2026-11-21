use async_trait::async_trait;

#[async_trait]
pub trait VpnTunnelDriver: Send + Sync {
    async fn start_tunnel(&self) -> anyhow::Result<()>;
    async fn stop_tunnel(&self) -> anyhow::Result<()>;
    async fn is_running(&self) -> bool;
}

#[async_trait]
pub trait SysProxyDriver: Send + Sync {
    async fn enable_proxy(&self, host: &str, port: u16) -> anyhow::Result<()>;
    async fn disable_proxy(&self) -> anyhow::Result<()>;
    async fn is_enabled(&self) -> bool;
}
