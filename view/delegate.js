// The page can request a review. Only the native router owns its recipient,
// scope and lifetime. Opening or dismissing the window never approves anything.
export function createCollaboration(row, input, post, add, button, effortName, revokeControls) {
  let enabled = false, route, current, catalogKey, review;
  const toggle = button(row, '', () => {
    arm(!enabled);
    input.focus();
  }, 'collaborate');
  toggle.id = 'collaborate';
  toggle.hidden = true;
  function arm(on) {
    enabled = on;
    toggle.ariaPressed = String(on);
    toggle.textContent = on ? '✓ 本次协作' : '⇄ 协作';
    input.placeholder = on ? '可请求另一方协助，发送前由你确认' : '给 dodo 发消息';
  }
  function consume() {
    if (!enabled || toggle.disabled) return false;
    arm(false);
    return true;
  }
  function createReview() {
    const dialog = add(document.body, 'dialog', '', 'review');
    dialog.id = 'delegateReview';
    dialog.ariaLabel = '确认跨服务协作';
    dialog.oncancel = e => e.preventDefault();
    const top = add(dialog, 'div', '', 'review-top');
    const heading = add(top, 'strong');
    const refresh = button(top, '刷新模型', () => decide('refresh'), 'link');
    const note = add(dialog, 'p');
    const revoke = add(dialog, 'div', '', 'scope-actions');
    const fields = add(dialog, 'div', '', 'review-fields');
    const model = add(fields, 'select');
    model.ariaLabel = '协作模型';
    model.id = 'delegateModel';
    const effort = add(fields, 'select');
    effort.ariaLabel = '协作思考强度';
    effort.id = 'delegateEffort';
    const task = add(dialog, 'textarea');
    task.id = 'delegateText';
    task.ariaLabel = '将发给协作方的内容，可编辑';
    const status = add(dialog, 'small');
    status.role = 'status';
    const foot = add(dialog, 'div', '', 'review-foot');
    button(foot, '停止本轮', () => decide('stop'), 'link').id = 'delegateStop';
    button(foot, '仅用当前模型', () => decide('decline')).id = 'delegateDecline';
    const approve = button(foot, '确认发送', e => {
      if (e?.detail > 1 || approve.disabled) return;
      decide('approve');
    });
    approve.id = 'delegateApprove';
    function decide(decision) {
      const {action, route, delegation:d} = current;
      if (decision === 'stop') return post({kind:'stop', action, route});
      const packet = {kind:'delegate',id:d.id,decision,route,action};
      if (decision === 'approve') {
        packet.choice = {provider:d.target,model:model.value,effort:effort.value};
        packet.text = task.value.trim();
      }
      approve.disabled = true;
      post(packet);
    }
    function validate() {
      const d = current.delegation;
      const text = task.value.trim();
      const invalid = !text || [...text].length > 4000 || text.includes('\0');
      status.textContent = d.loading ? '正在读取协作模型…' : d.error ||
        (!model.value ? '没有可用模型，请检查登录后刷新' : invalid ? '任务内容须为 1 至 4000 字' :
          '请移除敏感信息。仅发送框内任务，结果会回到当前对话。');
      approve.disabled = invalid || !model.value || !!d.loading;
      refresh.disabled = !!d.loading;
    }
    task.oninput = validate;
    model.onchange = () => {
      const m = current.delegation.models.find(m => m.id === model.value);
      effort.replaceChildren();
      for (const key of m?.efforts || []) {
        add(effort, 'option', effortName(key, current.appearance?.chinese)).value = key;
      }
      effort.hidden = !m?.efforts.length;
      effort.value = m?.default || '';
      validate();
    };
    function update(fresh) {
      const d = current.delegation;
      revokeControls(revoke, current);
      if (fresh) {
        heading.textContent = current.provider+' → '+d.name;
        const limits = d.target === 'codex' ? '只读、禁网' : '仅对话';
        note.textContent = d.name+' 协作方'+limits+'。将使用其账号额度，随后由 '+current.provider+' 汇总。';
        task.value = d.task;
        catalogKey = undefined;
      }
      const key = JSON.stringify(d.models);
      if (key !== catalogKey) {
        catalogKey = key;
        model.replaceChildren();
        for (const m of d.models) add(model, 'option', m.name).value = m.id;
        model.value = (d.models.find(m => m.preferred) || d.models[0])?.id || '';
        model.onchange();
      }
      validate();
      if (!dialog.open) dialog.showModal();
    }
    return {dialog, update};
  }
  function render(s) {
    const fresh = current?.delegation?.id !== s.delegation?.id;
    current = s;
    toggle.hidden = s.canCollaborate == null;
    toggle.disabled = !s.canCollaborate || s.busy || !s.ready || !!s.question;
    if (enabled && (toggle.disabled || route !== s.route)) arm(false);
    route = s.route;
    if (!enabled) {
      toggle.ariaPressed = 'false';
      toggle.textContent = '⇄ 协作';
    }
    const peer = s.provider === 'Antigravity' ? 'Codex' : 'Antigravity';
    toggle.title = toggle.ariaLabel =
      '仅本条消息允许请求 '+peer+' 协作，跨服务发送前由你确认';
    if (s.delegation) {
      review ??= createReview();
      review.update(fresh);
    } else if (review?.dialog.open) {
      review.dialog.close();
      if (!s.question) input.focus();
    }
  }
  return {render, consume};
}
