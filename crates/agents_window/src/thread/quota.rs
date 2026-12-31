//! The subscription numbers a turn's end refreshes, and what a failed turn
//! says when a limit is used up.

use agent_client_protocol_schema::v1 as schema;
use gpui::{Context, Task};
use serde_json::Value;

use super::{
    AGENT_METHOD_NAMES, AgentQuota, AgentThread, Harness, OMP_USAGE_METHOD, OptionCategory,
    QUOTA_REFRESH_INTERVAL, QUOTA_STALE_AFTER,
};
use crate::acp;

impl AgentThread {
    /// The model's provider and id, from a value such as omp's
    /// `anthropic/claude-opus-4-5`.
    pub fn model_route(&self) -> Option<(&str, &str)> {
        let model = self.option(OptionCategory::Model)?;
        model.current.split_once('/')
    }

    /// Whether the agent itself is asked for the subscription's numbers. The
    /// others' numbers come from their own sign-ins instead.
    fn agent_tells_quota(&self) -> bool {
        self.harness == Harness::Omp || self.features.quota == Some(true)
    }

    /// Keeps the numbers the agent tells fresh.
    pub(super) fn watch_quota(&mut self, cx: &mut Context<Self>) {
        if !self.agent_tells_quota() {
            return;
        }
        self._quota_timer = cx.spawn(async move |this, cx| {
            loop {
                if this.update(cx, |this, cx| this.refresh_quota(cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(QUOTA_REFRESH_INTERVAL).await;
            }
        });
    }

    pub(super) fn refresh_quota(&mut self, cx: &mut Context<Self>) {
        if !self.agent_tells_quota() || self.quota_unsupported {
            return;
        }
        if self.features.quota == Some(true) {
            self.refresh_agent_quota(cx);
            return;
        }
        let (Some(connection), Some(session_id)) = (&self.connection, &self.session_id) else {
            return;
        };
        let response = connection.request::<_, Value>(
            OMP_USAGE_METHOD,
            serde_json::json!({ "sessionId": session_id.0.as_ref() }),
        );
        self._quota_fetch = cx.spawn(async move |this, cx| {
            match response.await {
                Ok(response) => {
                    this.update(cx, |this, cx| {
                        this.quota_reports = response.get("reports").cloned();
                        this.quota_reports_time = Some(chrono::Utc::now());
                        this.quota_reports_stale = false;
                        cx.notify();
                    })
                    .ok();
                }
                Err(error) => {
                    log::info!("omp did not report subscription usage: {error:#}");
                    // An omp without the method answers every time the same
                    // way, so it is not asked again. After any other error
                    // the last numbers stay until the next answer.
                    if acp::is_method_missing(&error) {
                        this.update(cx, |this, _| {
                            this.quota_unsupported = true;
                            this._quota_timer = Task::ready(());
                        })
                        .ok();
                    } else {
                        this.update(cx, |this, cx| {
                            this.quota_reports_stale = true;
                            cx.notify();
                        })
                        .ok();
                    }
                }
            }
        });
    }

    /// `quota/status`. Codex reads the account for it, and Claude Code asks
    /// through the running session, so it is sent once there is one.
    pub(super) fn refresh_agent_quota(&mut self, cx: &mut Context<Self>) {
        let (Some(connection), Some(_)) = (&self.connection, &self.session_id) else {
            return;
        };
        let response = connection.request::<_, schema::QuotaStatusResponse>(
            AGENT_METHOD_NAMES.quota_status,
            schema::QuotaStatusRequest::new(),
        );
        self._quota_fetch = cx.spawn(async move |this, cx| {
            let response = response.await;
            this.update(cx, |this, cx| match response {
                Ok(response) => this.take_agent_quota(response.pools, cx),
                Err(error) => {
                    log::info!("the agent did not report its limits: {error:#}");
                    let now = cx.background_executor().now();
                    let quota = AgentQuota {
                        is_stale: this
                            .agent_quota_told_at
                            .is_some_and(|told_at| now - told_at >= QUOTA_STALE_AFTER),
                        ..this.agent_quota.clone().unwrap_or_default()
                    };
                    this.set_agent_quota(quota, cx);
                }
            })
            .ok();
        });
    }

    pub(super) fn take_agent_quota(
        &mut self,
        pools: Vec<schema::QuotaPool>,
        cx: &mut Context<Self>,
    ) {
        self.agent_quota_told_at = Some(cx.background_executor().now());
        self.agent_quota_time = Some(chrono::Utc::now());
        self.set_agent_quota(
            AgentQuota {
                pools,
                is_stale: false,
            },
            cx,
        );
    }

    /// Agents repeat the same numbers, and the footer is only drawn again for
    /// others.
    pub(super) fn set_agent_quota(&mut self, quota: AgentQuota, cx: &mut Context<Self>) {
        if self.agent_quota.as_ref() != Some(&quota) {
            self.agent_quota = Some(quota);
            cx.notify();
        }
    }

    /// What to say when a turn ended because a limit of the account is used up.
    pub(super) fn limit_reached(&self, error: &anyhow::Error) -> Option<String> {
        let error = error.downcast_ref::<acp::RpcError>()?;
        let exceeded = error.quota_exceeded.as_ref()?;
        if self.features.quota != Some(true) {
            return None;
        }
        let pools = self
            .agent_quota
            .as_ref()
            .map_or(&[][..], |quota| quota.pools.as_slice());
        Some(crate::usage::limit_reached_text(
            self.harness.name(),
            &error.message,
            exceeded,
            pools,
            chrono::Local::now(),
        ))
    }
}
