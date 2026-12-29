//! E study 后端服务。
//!
//! 模块一览：
//!
//! | 模块 | 职责 |
//! | --- | --- |
//! | [`config`] | 配置从哪里来、怎样才算合法 |
//! | [`state`] | 所有处理器共享的依赖 |
//! | [`routes`] | HTTP 入口：路由装配、健康检查、`serve` 命令 |
//! | [`infra`] | 进程之外的东西：MySQL、Redis、AI 服务、数据库迁移、密码哈希与令牌 |
//! | [`media`] | 插画与朗读：按内容哈希存成本地文件，并提供给浏览器 |
//! | [`practice`] | 情景对话：开始一局、逐轮作答、计分、回顾 |
//! | [`vocab`] | 单词学习：词库与词典、今日任务、跟写的结果、学习统计 |
//! | [`shared`] | 多个模块共用、又不属于任何一个模块的东西 |
//! | [`bootstrap_data`] | 首次启动时创建初始管理员 |
//! | [`middleware`] | HTTP 中间件：请求 ID、指标、安全响应头 |
//! | [`auth`] / [`user`] / [`role`] / [`permission`] / [`audit`] / [`online`] | 业务模块：登录、用户、角色、权限、日志、在线会话 |
//! | [`observability`] | 结构化日志与 Prometheus 指标 |
//! | [`error`] / [`response`] | 统一的错误类型与响应包 |
//!
//! 分层约定（后续里程碑的业务模块遵守）：
//! handler → service → repository → domain，依赖只能从上往下。

pub mod ai;
pub mod audit;
pub mod auth;
pub mod bootstrap;
pub mod bootstrap_data;
pub mod compiler;
pub mod config;
pub mod error;
pub mod infra;
pub mod listening;
pub mod media;
pub mod middleware;
pub mod observability;
pub mod online;
pub mod permission;
pub mod practice;
pub mod response;
pub mod role;
pub mod routes;
pub mod shared;
pub mod state;
pub mod user;
pub mod vocab;
