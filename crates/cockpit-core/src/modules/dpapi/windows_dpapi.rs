//! Windows DPAPI 凭据解密实现

#[cfg(target_os = "windows")]
use windows::Win32::Security::Cryptography::{
    CryptUnprotectData, CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN,
};

/// 使用 Windows DPAPI 解密加密的字节数据
#[cfg(target_os = "windows")]
pub fn unprotect_data(encrypted_bytes: &[u8]) -> anyhow::Result<Vec<u8>> {
    if encrypted_bytes.is_empty() {
        return Ok(Vec::new());
    }

    let mut in_blob = CRYPT_INTEGER_BLOB {
        cbData: encrypted_bytes.len() as u32,
        pbData: encrypted_bytes.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };

    unsafe {
        let result = CryptUnprotectData(
            &mut in_blob,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        );

        if result.is_err() {
            return Err(anyhow::anyhow!("CryptUnprotectData failed: {:?}", result.err()));
        }

        if out_blob.pbData.is_null() || out_blob.cbData == 0 {
            return Ok(Vec::new());
        }

        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let bytes = slice.to_vec();

        // 释放由 LocalAlloc 分配的内存
        windows::Win32::Foundation::LocalFree(windows::Win32::Foundation::HLOCAL(out_blob.pbData as _));

        Ok(bytes)
    }
}

/// 非 Windows 平台占位实现
#[cfg(not(target_os = "windows"))]
pub fn unprotect_data(_encrypted_bytes: &[u8]) -> anyhow::Result<Vec<u8>> {
    Err(anyhow::anyhow!("DPAPI unprotect is only supported on Windows"))
}

/// 解密 DPAPI 前缀（如 DPAPI / v10 等）包装的数据
pub fn decrypt_dpapi_payload(payload: &[u8]) -> anyhow::Result<Vec<u8>> {
    let data_to_decrypt = if payload.starts_with(b"DPAPI") {
        &payload[5..]
    } else {
        payload
    };

    unprotect_data(data_to_decrypt)
}
