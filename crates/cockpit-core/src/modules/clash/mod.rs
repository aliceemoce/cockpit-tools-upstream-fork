//! Clash 外部控制器 (External Controller) 深度集成模块
//!
//! 提供对 Clash / Mihomo / Clash Meta 等 RESTful 接口的完整控制：
//! 1. 代理组 (Proxy Groups) 与节点列表枚举
//! 2. 节点即时切换 (Selector / Fallback)
//! 3. 节点延迟探测与健康检查
//! 4. 动态代理链出口流转

pub mod client;
pub mod group;
pub mod upstream;

pub use client::*;
pub use group::*;
pub use upstream::*;
