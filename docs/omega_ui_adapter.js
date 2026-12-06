/* OMEGA integration adapter for the user-supplied OMEGA mobile UI.
 * Thin boundary only: no agent logic lives here. All actions call the local
 * OMEGA API, which executes the real release CLI with authorization.
 */
(() => {
  'use strict';
  const liveData = Object.create(null);
  let busy = false;

  const API_BASE = window.OMEGA_API_BASE || '';

  async function api(path, options = {}) {
    try {
      const response = await fetch(API_BASE + path, options);
      return await response.json();
    } catch (error) {
      return { ok: false, error: String(error && error.message || error) };
    }
  }

  const baseGo = window.go;
  const baseContent = window.content;

  function prefetch(page) {
    const jobs = {
      code: () => api('/api/repo?q=fn'),
      artifacts: () => api('/api/release'),
      activity: () => api('/api/audit'),
      task: () => api('/api/evaluate'),
      capabilities: () => api('/api/catalogue?q=file'),
      security: () => api('/api/health'),
      evolution: () => api('/api/proposals'),
      proposal: () => api('/api/proposals'),
      providers: () => api('/api/health'),
    };
    const job = jobs[page];
    if (!job) return;
    job().then((result) => {
      liveData[page] = result.ok ? result.output : ('ERROR ' + result.error);
      render();
    });
  }

  window.go = function (page) {
    if (typeof baseGo === 'function') baseGo(page);
    prefetch(page);
  };

  window.content = function () {
    const html = typeof baseContent === 'function' ? baseContent() : '';
    const data = liveData[page];
    if (!data) return html;
    return '<div class="box"><h3>OMEGA · live harness data</h3>' +
      '<pre class="terminal" style="min-height:0;max-height:220px">' + esc(data) + '</pre>' +
      '<p class="sub">Returned by the real local CLI. Other panels are being migrated to live data.</p>' +
      '</div>' + html;
  };

  window.send = async function () {
    if (!draft.trim() || busy) return;
    let chat = data.chats.find((item) => item.id === currentChat);
    if (!chat) {
      chat = {
        id: Date.now().toString(36),
        title: draft.trim().slice(0, 52),
        time: Date.now(),
        messages: [],
      };
      data.chats.unshift(chat);
      currentChat = chat.id;
    }
    const text = draft.trim();
    chat.messages.push({
      role: 'user',
      text: text + (attachments.length ? '\nAttached context: ' + attachments.join(', ') : ''),
    });
    const reply = { role: 'assistant', text: 'Running OMEGA…' };
    chat.messages.push(reply);
    draft = '';
    attachments = [];
    busy = true;
    persist();
    go('chat');

    const query = encodeURIComponent(text);
    let result = await api('/api/live-task?task=' + query, { method: 'POST' });
    const source = result.ok ? 'live provider' : null;
    if (!result.ok) result = await api('/api/task?task=' + query, { method: 'POST' });
    reply.text = ('[' + (source || 'deterministic fixture') + ']\n') +
      (result.ok ? result.output : ('ERROR ' + result.error));
    busy = false;
    persist();
    render();
  };

  window.activeRunForChat = function () {
    return busy;
  };

  window.omegaStopRun = function () {
    busy = false;
    render();
    toast('Local request cannot be cancelled from this interface');
  };

  window.omegaRunCommand = async function (event) {
    event.preventDefault();
    const input = document.getElementById('termInput');
    const cmd = (input && input.value || '').trim();
    if (!cmd) return;
    if (cmd === 'clear') {
      term = ['~/workspace $ '];
      render();
      return;
    }
    const result = await api('/api/status', { method: 'POST' });
    term[term.length - 1] = '~/workspace $ ' + cmd;
    term.push(result.ok ? result.output : ('ERROR ' + result.error), '~/workspace $ ');
    term = term.slice(-100);
    render();
  };

  document.documentElement.dataset.omegaIntegration = 'active';
})();

