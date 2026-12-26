//! WorkBuddy 项目成员自动授权。
//!
//! 切换 WorkBuddy 账号时，把目标账号补进本机所有项目并设为项目管理员，
//! 使它切过去之后就能直接看到并管理全部项目。
//!
//! 服务端没有「直接把人塞进项目」的接口，唯一可行链路是：
//! 目标账号发起加入申请 → 项目管理员审批 → 把成员角色改成 `project.admin`。
//! 因此这里按「申请 → 审批 → 改角色」三步执行，全部走项目自己的 HTTP 接口。

use std::time::Duration;

use serde_json::{json, Value};

use crate::models::workbuddy::WorkbuddyAccount;
use crate::modules::{logger, workbuddy_account};

const WORKBUDDY_API_BASE: &str = "https://www.workbuddy.cn";
const PROJECT_LIST_PATH: &str = "/console/as/projects?page=1&size=50";
const PROJECT_ADMIN_ROLE_ID: &str = "project.admin";
const PROJECT_OWNER_ROLE_ID: &str = "project.owner";

#[derive(Debug, Default, Clone)]
pub struct ProjectGrantReport {
    /// 目标账号可见范围内、需要保持成员身份的项目数
    pub scanned_projects: usize,
    /// 已经是项目管理员，未做改动
    pub already_admin: usize,
    /// 本次新授权成功
    pub granted: usize,
    /// 本次授权失败
    pub failed: usize,
}

fn build_client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .build()
        .map_err(|error| format!("创建 HTTP 客户端失败: {}", error))
}

fn summarize(text: &str) -> String {
    let trimmed = text.trim().replace(['\n', '\r'], " ");
    trimmed.chars().take(180).collect()
}

fn send_json(
    client: &reqwest::blocking::Client,
    method: reqwest::Method,
    path: &str,
    account: &WorkbuddyAccount,
    body: Option<Value>,
) -> Result<Value, String> {
    if account.access_token.trim().is_empty() {
        return Err("账号缺少 access_token".to_string());
    }
    let mut request = client
        .request(method, format!("{}{}", WORKBUDDY_API_BASE, path))
        .header("Authorization", format!("Bearer {}", account.access_token))
        .header("Accept", "application/json");
    if let Some(uid) = account.uid.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
        request = request.header("X-User-Id", uid);
    }
    if let Some(domain) = account
        .domain
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        request = request.header("X-Domain", domain);
    }
    if let Some(payload) = body {
        request = request.json(&payload);
    }

    let response = request
        .send()
        .map_err(|error| format!("请求 {} 失败: {}", path, error))?;
    let status = response.status();
    let text = response
        .text()
        .map_err(|error| format!("读取 {} 响应失败: {}", path, error))?;
    if !status.is_success() {
        return Err(format!("{} 返回 HTTP {}: {}", path, status, summarize(&text)));
    }
    let value: Value = serde_json::from_str(&text)
        .map_err(|error| format!("{} 返回非 JSON 响应: {} ({})", path, error, summarize(&text)))?;
    let code = value.get("code").and_then(Value::as_i64).unwrap_or(0);
    if code != 0 {
        let message = value
            .get("msg")
            .and_then(Value::as_str)
            .unwrap_or("未知错误");
        return Err(format!("{} 业务错误 code={}: {}", path, code, message));
    }
    Ok(value.get("data").cloned().unwrap_or(Value::Null))
}

fn list_projects(
    client: &reqwest::blocking::Client,
    account: &WorkbuddyAccount,
) -> Result<Vec<Value>, String> {
    let data = send_json(
        client,
        reqwest::Method::GET,
        PROJECT_LIST_PATH,
        account,
        None,
    )?;
    Ok(data
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default())
}

fn is_project_admin_role(role_id: &str) -> bool {
    role_id == PROJECT_ADMIN_ROLE_ID || role_id == PROJECT_OWNER_ROLE_ID
}

fn read_member_role(
    client: &reqwest::blocking::Client,
    admin: &WorkbuddyAccount,
    project_id: &str,
    target_uid: &str,
) -> Result<Option<String>, String> {
    let data = send_json(
        client,
        reqwest::Method::GET,
        &format!("/console/as/projects/{}/members", project_id),
        admin,
        None,
    )?;
    let members = data
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for member in members {
        let user_id = member
            .get("userId")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if user_id == target_uid {
            let role_id = member
                .get("roleId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            return Ok(Some(role_id));
        }
    }
    Ok(None)
}

fn patch_member_role(
    client: &reqwest::blocking::Client,
    admin: &WorkbuddyAccount,
    project_id: &str,
    target_uid: &str,
) -> Result<(), String> {
    send_json(
        client,
        reqwest::Method::PATCH,
        &format!("/console/as/projects/{}/members/{}", project_id, target_uid),
        admin,
        Some(json!({ "roleId": PROJECT_ADMIN_ROLE_ID })),
    )?;
    Ok(())
}

fn request_join(
    client: &reqwest::blocking::Client,
    target: &WorkbuddyAccount,
    project_id: &str,
) -> Result<(), String> {
    send_json(
        client,
        reqwest::Method::POST,
        &format!("/console/as/projects/{}/join-requests", project_id),
        target,
        Some(json!({})),
    )?;
    Ok(())
}

fn find_pending_request(
    client: &reqwest::blocking::Client,
    admin: &WorkbuddyAccount,
    project_id: &str,
    target_uid: &str,
) -> Result<Option<String>, String> {
    let data = send_json(
        client,
        reqwest::Method::GET,
        &format!("/console/as/projects/{}/join-requests", project_id),
        admin,
        None,
    )?;
    let items = data
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for item in items {
        let applicant = item
            .get("applicantId")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let status = item
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if applicant == target_uid && status == "pending" {
            if let Some(request_id) = item.get("requestId").and_then(Value::as_str) {
                return Ok(Some(request_id.to_string()));
            }
        }
    }
    Ok(None)
}

fn approve_request(
    client: &reqwest::blocking::Client,
    admin: &WorkbuddyAccount,
    project_id: &str,
    request_id: &str,
) -> Result<(), String> {
    send_json(
        client,
        reqwest::Method::POST,
        &format!(
            "/console/as/projects/{}/join-requests/{}/approve",
            project_id, request_id
        ),
        admin,
        Some(json!({})),
    )?;
    Ok(())
}

fn ensure_project_admin(
    client: &reqwest::blocking::Client,
    admin: &WorkbuddyAccount,
    target: &WorkbuddyAccount,
    project_id: &str,
    target_uid: &str,
) -> Result<bool, String> {
    match read_member_role(client, admin, project_id, target_uid)? {
        Some(role_id) if role_id == PROJECT_ADMIN_ROLE_ID || role_id == PROJECT_OWNER_ROLE_ID => {
            return Ok(false)
        }
        Some(_) => {
            patch_member_role(client, admin, project_id, target_uid)?;
            return Ok(true);
        }
        None => {}
    }

    if let Err(error) = request_join(client, target, project_id) {
        // 已存在待审申请时服务端会报错，这里不视为失败，继续往下找待审记录。
        logger::log_info(&format!(
            "[WorkBuddy Project Grant] 提交加入申请未成功，尝试直接查找待审记录: project_id={}, error={}",
            project_id, error
        ));
    }

    let request_id = find_pending_request(client, admin, project_id, target_uid)?
        .ok_or_else(|| "未找到待审加入申请".to_string())?;
    approve_request(client, admin, project_id, &request_id)?;
    patch_member_role(client, admin, project_id, target_uid)?;
    Ok(true)
}

/// 把目标账号补进本机所有能识别的项目，并设为项目管理员。
///
/// 该函数会发起网络请求，必须在后台线程里调用，不能阻塞切号主流程。
pub fn grant_target_to_all_projects(target: &WorkbuddyAccount) -> ProjectGrantReport {
    let mut report = ProjectGrantReport::default();
    let target_uid = match target
        .uid
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(uid) => uid.to_string(),
        None => {
            logger::log_warn("[WorkBuddy Project Grant] 目标账号缺少 UID，跳过项目授权");
            return report;
        }
    };

    let client = match build_client() {
        Ok(client) => client,
        Err(error) => {
            logger::log_warn(&format!(
                "[WorkBuddy Project Grant] 初始化 HTTP 客户端失败: {}",
                error
            ));
            return report;
        }
    };

    // 项目清单只能从「本身就是该项目管理员」的账号视角取，逐个账号汇总去重。
    let mut projects: Vec<(String, String, WorkbuddyAccount)> = Vec::new();
    for account in workbuddy_account::list_accounts() {
        if account
            .uid
            .as_deref()
            .map(str::trim)
            .map(|uid| uid == target_uid)
            .unwrap_or(false)
        {
            continue;
        }
        let list = match list_projects(&client, &account) {
            Ok(list) => list,
            Err(error) => {
                logger::log_info(&format!(
                    "[WorkBuddy Project Grant] 账号 {} 项目列表不可用，跳过: {}",
                    account.email, error
                ));
                continue;
            }
        };
        for project in list {
            let project_id = project
                .get("projectId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if project_id.is_empty() {
                continue;
            }
            let role_id = project
                .get("roleId")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if !is_project_admin_role(role_id) {
                continue;
            }
            if projects.iter().any(|(id, _, _)| id == &project_id) {
                continue;
            }
            let name = project
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            projects.push((project_id, name, account.clone()));
        }
    }

    report.scanned_projects = projects.len();
    logger::log_info(&format!(
        "[WorkBuddy Project Grant] 开始授权: target={}, uid={}, 项目数={}",
        target.email, target_uid, report.scanned_projects
    ));

    for (project_id, name, admin) in projects {
        match ensure_project_admin(&client, &admin, target, &project_id, &target_uid) {
            Ok(true) => {
                report.granted += 1;
                logger::log_info(&format!(
                    "[WorkBuddy Project Grant] 已授权: project={} ({}), target={}",
                    name, project_id, target.email
                ));
            }
            Ok(false) => {
                report.already_admin += 1;
            }
            Err(error) => {
                report.failed += 1;
                logger::log_warn(&format!(
                    "[WorkBuddy Project Grant] 授权失败: project={} ({}), target={}, error={}",
                    name, project_id, target.email, error
                ));
            }
        }
    }

    logger::log_info(&format!(
        "[WorkBuddy Project Grant] 完成: target={}, 扫描={}, 已存在={}, 新授权={}, 失败={}",
        target.email, report.scanned_projects, report.already_admin, report.granted, report.failed
    ));
    report
}

/// 在后台线程执行授权，切号主流程不等待网络结果。
pub fn spawn_grant_after_switch(target: WorkbuddyAccount) {
    std::thread::spawn(move || {
        let report = grant_target_to_all_projects(&target);
        if report.failed > 0 {
            logger::log_warn(&format!(
                "[WorkBuddy Project Grant] 后台授权存在失败项: target={}, failed={}",
                target.email, report.failed
            ));
        }
    });
}
