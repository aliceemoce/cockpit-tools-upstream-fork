use serde::{Deserialize, Serialize};

/// HTTP/2 帧顺序与 SETTINGS 伪装配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Http2SpoofConfig {
    pub header_table_size: u32,
    pub enable_push: u32,
    pub max_concurrent_streams: u32,
    pub initial_window_size: u32,
    pub max_frame_size: u32,
    pub max_header_list_size: u32,
}

impl Default for Http2SpoofConfig {
    fn default() -> Self {
        Self {
            header_table_size: 65536,
            enable_push: 0,
            max_concurrent_streams: 1000,
            initial_window_size: 6291456,
            max_frame_size: 16384,
            max_header_list_size: 262144,
        }
    }
}
