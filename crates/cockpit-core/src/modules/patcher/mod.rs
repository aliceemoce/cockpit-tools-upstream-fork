//! IDE 深度二进制与配置 Patch 模块
//!
//! 1. Cursor: Machine ID 确定性种子生成、自校验与 Checksum 绕过
//! 2. Kiro: main.js 补丁注入与 MachineGuid 重置
//! 3. Qoder: Cosy 拦截与 Work bundle 补丁

pub mod cursor_patch;
pub mod kiro_patch;
pub mod qoder_patch;

pub use cursor_patch::*;
pub use kiro_patch::*;
pub use qoder_patch::*;
