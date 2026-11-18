import pathlib

p = pathlib.Path("crates/estarus/src/agent/core_turn.rs")
t = p.read_text(encoding="utf-8")

# 1) round_without_calls: nueva firma
old_sig = """pub fn round_without_calls<'a>(
    r: &mut CoreTurnRunner,
    result: &ChatToolsResult,
    _planning: bool,
    services: &'a mut RoundServices<'a>,
) -> TurnOutcome {"""
new_sig = """#[allow(clippy::too_many_arguments)]
pub fn round_without_calls(
    r: &mut CoreTurnRunner,
    result: &ChatToolsResult,
    _planning: bool,
    provider: &mut dyn super::provider_adapter::ProviderAdapter,
    cowork: &crate::stores::cowork::CoworkStore,
    plan_gate: &super::plan::PlanApprovalGate,
    persist: Option<&crate::stores::cowork::CoworkStore>,
    dispatch: Option<&mut dyn FnMut(&str, &str) -> AgentToolStep>,
    force_rewrite: Option<&dyn Fn(&TurnContext, &TaskSpec) -> Vec<AgentToolStep>>,
    computer_names: &[String],
) -> TurnOutcome {"""
assert old_sig in t, "sig wo"
t = t.replace(old_sig, new_sig, 1)

# 2) round_with_calls: nueva firma
old_sig2 = """pub fn round_with_calls<'a>(
    r: &mut CoreTurnRunner,
    result: &ChatToolsResult,
    calls: &[estarus_rules::types_chat::ChatToolCall],
    planning: bool,
    services: &'a mut RoundServices<'a>,
) -> TurnOutcome {"""
new_sig2 = """#[allow(clippy::too_many_arguments)]
pub fn round_with_calls(
    r: &mut CoreTurnRunner,
    result: &ChatToolsResult,
    calls: &[estarus_rules::types_chat::ChatToolCall],
    planning: bool,
    provider: &mut dyn super::provider_adapter::ProviderAdapter,
    execute_batch: ExecuteBatchSeam<'_>,
    persist: Option<&crate::stores::cowork::CoworkStore>,
    computer_names: &[String],
    model_vision: bool,
) -> TurnOutcome {"""
assert old_sig2 in t, "sig wc"
t = t.replace(old_sig2, new_sig2, 1)

# 3) cuerpos: services.X → los nuevos parámetros
t = t.replace("spanish_plan_with(&r.ctx, plan, services.provider)", "spanish_plan_with(&r.ctx, plan, provider)")
t = t.replace("services.provider.complete_tools(&r.ctx, &r.model, &verdict_parsed, &[], 0.2, 0, \"\")",
              "provider.complete_tools(&r.ctx, &r.model, &verdict_parsed, &[], 0.2, 0, \"\")")
t = t.replace("(services.execute_batch)(&r.ctx, &filtered, &r.tools.clone(), &fallback, skip_exec, &r.permission.clone())",
              "execute_batch(&r.ctx, &filtered, &r.tools.clone(), &fallback, skip_exec, &r.permission.clone())")
t = t.replace("services.persist,", "persist,")
t = t.replace("services.persist)", "persist)")
t = t.replace("services.dispatch.as_deref_mut()", "dispatch")
t = t.replace("""        if let Some(force_rewrite) = services.force_rewrite {""",
              """        if let Some(force_rewrite) = force_rewrite {""")
t = t.replace("services.computer_names", "computer_names")
t = t.replace("services.model_vision", "model_vision")
t = t.replace("super::plan::persist_session_plan(services.cowork,", "super::plan::persist_session_plan(cowork,")
t = t.replace("super::plan::clear_pending_plan(services.cowork,", "super::plan::clear_pending_plan(cowork,")
t = t.replace("""        let approved = super::plan::await_plan_approval(
            services.plan_gate,
            Some(services.cowork),""",
"""        let approved = super::plan::await_plan_approval(
            plan_gate,
            Some(cowork),""")

# 4) eliminar el struct RoundServices completo
i = t.find("/// Los servicios del `App` que consumen las ramas del runner.")
j = t.find("/// `roundWithoutCalls`")
assert i > 0 and j > i, "roundservices bounds"
t = t[:i] + t[j:]

# 5) los dos call sites de run_core_turn
old_call = """        let outcome = if calls.is_empty() {
            let mut complete: &mut dyn FnMut(&TurnContext, &str, &[ChatMessage]) -> Result<ChatToolsResult, String> =
                &mut |ctx, m, msgs| services.provider.complete_tools(ctx, m, msgs, &[], 0.3, 0, "");
            let mut round_services = RoundServices {
                provider: &mut *services.provider,
                execute_batch: services.execute_batch,
                model_vision: services.model_vision,
                computer_names: services.computer_names,
                cowork: services.cowork,
                plan_gate: services.plan_gate,
                policy: services.policy,
                persist: Some(services.cowork),
                force_rewrite: services.force_rewrite.as_ref().map(|f| &**f),
                dispatch: services.dispatch_salvage.as_deref_mut(),
            };
            round_without_calls(&mut r, &result, planning, &mut round_services)
        } else {
            let mut complete: &mut dyn FnMut(&TurnContext, &str, &[ChatMessage]) -> Result<ChatToolsResult, String> =
                &mut |ctx, m, msgs| services.provider.complete_tools(ctx, m, msgs, &[], 0.3, 0, "");
            let mut round_services = RoundServices {
                provider: &mut *services.provider,
                execute_batch: services.execute_batch,
                model_vision: services.model_vision,
                computer_names: services.computer_names,
                cowork: services.cowork,
                plan_gate: services.plan_gate,
                policy: services.policy,
                persist: Some(services.cowork),
                force_rewrite: services.force_rewrite.as_ref().map(|f| &**f),
                dispatch: services.dispatch_salvage.as_deref_mut(),
            };
            round_with_calls(&mut r, &result, &calls, planning, &mut round_services)
        };"""
new_call = """        let outcome = if calls.is_empty() {
            round_without_calls(
                &mut r,
                &result,
                planning,
                &mut *services.provider,
                services.cowork,
                services.plan_gate,
                Some(services.cowork),
                services.dispatch_salvage.as_deref_mut(),
                services.force_rewrite,
                services.computer_names,
            )
        } else {
            round_with_calls(
                &mut r,
                &result,
                &calls,
                planning,
                &mut *services.provider,
                &mut *services.execute_batch,
                Some(services.cowork),
                services.computer_names,
                services.model_vision,
            )
        };"""
assert old_call in t, "call sites"
t = t.replace(old_call, new_call, 1)

p.write_text(t, encoding="utf-8")
print("ok")
