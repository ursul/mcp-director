<script lang="ts">
  import { onMount } from 'svelte';
  import {
    getBackends,
    getBackendStatus,
    getClients,
    getConfig,
    enableAuth,
    login,
    getTools,
    reloadConfig,
    updateConfig
  } from '$lib/api';
  import {
    Activity,
    AlertCircle,
    AlertTriangle,
    Loader2,
    RefreshCw,
    Server,
    Settings,
    Users,
    Wrench
  } from 'lucide-svelte';

  let configData = null;
  let backends = [];
  let tools = [];
  let clients = [];
  let statusByName = new Map();
  let error = '';
  let loading = true;
  let refreshing = false;
  let reloading = false;
  let actionMessage = '';
  let actionError = '';
  let lastUpdated = null;
  let showAuthForm = false;
  let authForm = { username: '', password: '', confirm: '' };
  let authFormError = '';
  let authSaving = false;

  const CLIENT_PREVIEW_COUNT = 5;
  function statusClass(status) {
    if (status === 'healthy') {
      return 'bg-green-100 text-green-800';
    }
    if (status === 'unhealthy') {
      return 'bg-red-100 text-red-800';
    }
    if (status === 'stopped') {
      return 'bg-gray-100 text-gray-800';
    }
    return 'bg-yellow-100 text-yellow-800';
  }

  function statusLabel(status) {
    if (status === 'healthy') {
      return 'Healthy';
    }
    if (status === 'unhealthy') {
      return 'Unhealthy';
    }
    if (status === 'stopped') {
      return 'Stopped';
    }
    return 'Unknown';
  }

  function formatLastRequest(ms) {
    if (!ms) {
      return 'No activity';
    }
    return new Date(ms).toLocaleString();
  }

  function formatParams(params) {
    if (!params || Object.keys(params).length === 0) {
      return '';
    }
    return Object.entries(params)
      .map(([key, value]) => `${key}=${value}`)
      .join('&');
  }

  function formatEndpoint(client) {
    const query = formatParams(client.params);
    if (!query) {
      return client.endpoint;
    }
    return `${client.endpoint}?${query}`;
  }

  async function loadDashboard({ silent = false } = {}) {
    if (silent) {
      refreshing = true;
    } else {
      loading = true;
    }
    error = '';
    if (!silent) {
      actionMessage = '';
      actionError = '';
    }
    try {
      const [configResp, backendsResp, toolsResp, clientsResp] = await Promise.all([
        getConfig(),
        getBackends(),
        getTools(),
        getClients()
      ]);

      if (
        configResp?.status === 'unauthorized' ||
        backendsResp?.status === 'unauthorized' ||
        toolsResp?.status === 'unauthorized' ||
        clientsResp?.status === 'unauthorized'
      ) {
        return;
      }

      if (!configResp || configResp.status !== 'ok') {
        throw new Error(configResp?.message || 'Failed to load configuration');
      }
      if (!backendsResp || backendsResp?.status === 'error') {
        throw new Error(backendsResp?.message || 'Failed to load servers');
      }
      if (!toolsResp || toolsResp?.status === 'error') {
        throw new Error(toolsResp?.message || 'Failed to load tools');
      }
      if (!clientsResp || (clientsResp?.status && clientsResp.status !== 'ok')) {
        throw new Error(clientsResp?.message || 'Failed to load clients');
      }

      configData = configResp.config;
      backends = backendsResp.servers || [];
      tools = toolsResp.tools || [];
      clients = clientsResp.clients || [];

      const statusEntries = await Promise.all(
        backends.map(async (name) => {
          try {
            const statusResp = await getBackendStatus(name);
            if (statusResp?.status === 'unauthorized') {
              return [name, 'unknown'];
            }
            if (statusResp?.status === 'error') {
              return [name, 'unknown'];
            }
            return [name, statusResp.status || 'unknown'];
          } catch (err) {
            return [name, 'unknown'];
          }
        })
      );
      statusByName = new Map(statusEntries);
      lastUpdated = Date.now();
    } catch (e) {
      error = e.message || e.toString();
    } finally {
      loading = false;
      refreshing = false;
    }
  }

  async function handleReloadConfig() {
    if (reloading) {
      return;
    }
    reloading = true;
    actionMessage = '';
    actionError = '';
    try {
      const resp = await reloadConfig();
      if (resp?.status === 'unauthorized') {
        return;
      }
      if (!resp || resp.status !== 'ok') {
        throw new Error(resp?.message || 'Failed to reload config');
      }
      actionMessage = 'Config reload requested.';
      await loadDashboard({ silent: true });
    } catch (e) {
      actionError = e.message || e.toString();
    } finally {
      reloading = false;
    }
  }

  function openAuthForm() {
    authForm = {
      username: authSettings.username || 'admin',
      password: '',
      confirm: ''
    };
    authFormError = '';
    showAuthForm = true;
  }

  async function handleDisableAuth() {
    if (!configData || authSaving) {
      return;
    }
    authSaving = true;
    actionMessage = '';
    actionError = '';
    try {
      const nextConfig = {
        ...configData,
        settings: {
          ...configData.settings,
          auth: {
            ...configData.settings.auth,
            enabled: false
          }
        }
      };
      const resp = await updateConfig(nextConfig);
      if (resp?.status === 'unauthorized') {
        return;
      }
      if (!resp || resp.status !== 'ok') {
        throw new Error(resp?.message || 'Failed to disable auth');
      }
      configData = nextConfig;
      actionMessage = 'Authentication disabled.';
    } catch (e) {
      actionError = e.message || e.toString();
    } finally {
      authSaving = false;
    }
  }

  async function handleEnableAuth() {
    if (!configData || authSaving) {
      return;
    }
    authFormError = '';
    const username = authForm.username.trim();
    if (!username) {
      authFormError = 'Username is required.';
      return;
    }
    if (!authForm.password) {
      authFormError = 'Password is required.';
      return;
    }
    if (authForm.password !== authForm.confirm) {
      authFormError = 'Passwords do not match.';
      return;
    }
    authSaving = true;
    actionMessage = '';
    actionError = '';
    try {
      const resp = await enableAuth(username, authForm.password);
      if (resp?.status === 'unauthorized') {
        return;
      }
      if (!resp || resp.status !== 'ok') {
        throw new Error(resp?.message || 'Failed to enable auth');
      }
      if (resp.config) {
        configData = resp.config;
      }
      await login(username, authForm.password);
      showAuthForm = false;
      authForm = { username: '', password: '', confirm: '' };
      actionMessage = 'Authentication enabled.';
    } catch (e) {
      actionError = e.message || e.toString();
    } finally {
      authSaving = false;
    }
  }

  function handleAuthToggle() {
    if (authSettings.enabled) {
      handleDisableAuth();
    } else {
      openAuthForm();
    }
  }

  onMount(() => {
    loadDashboard();
  });

  $: configuredServers = Object.entries(configData?.servers || {});
  $: runningSet = new Set(backends);
  $: serverRows = configuredServers.map(([name, config]) => {
    const status = runningSet.has(name) ? (statusByName.get(name) || 'unknown') : 'stopped';
    const detail = config?.transport === 'http' ? config?.url : config?.command;
    return {
      name,
      transport: config?.transport || 'unknown',
      detail: detail || '',
      status
    };
  });
  $: issueRows = serverRows.filter((row) => row.status !== 'healthy');
  $: recentClients = [...clients]
    .sort((a, b) => (b.last_request_ms || 0) - (a.last_request_ms || 0))
    .slice(0, CLIENT_PREVIEW_COUNT);
  $: lastUpdatedLabel = lastUpdated ? new Date(lastUpdated).toLocaleTimeString() : '—';
  $: httpSettings = configData?.settings?.http || {};
  $: webSettings = configData?.settings?.web || {};
  $: stdioSettings = configData?.settings?.stdio || {};
  $: authSettings = configData?.settings?.auth || {};
  $: httpEndpoint = httpSettings.enabled
    ? `http://${httpSettings.host || '127.0.0.1'}:${httpSettings.port || 3000}`
    : 'Disabled';
</script>

<svelte:head>
  <title>Dashboard | MCP Director</title>
</svelte:head>

<div class="space-y-8">
  <header class="flex flex-col gap-4 sm:flex-row sm:items-start sm:justify-between">
    <div>
      <h1 class="text-3xl font-extrabold text-gray-900 tracking-tight">Dashboard</h1>
      <p class="mt-2 text-sm text-gray-600">Overview of your MCP environment.</p>
    </div>
    <div class="flex flex-wrap gap-2">
      <button
        type="button"
        on:click={() => loadDashboard({ silent: true })}
        class="inline-flex items-center gap-2 rounded-lg border border-gray-300 bg-white px-3 py-2 text-sm font-semibold text-gray-700 hover:bg-gray-50 disabled:opacity-60"
        disabled={loading || refreshing}
      >
        <RefreshCw size={16} class={refreshing ? 'animate-spin' : ''} />
        Refresh
      </button>
      <button
        type="button"
        on:click={handleReloadConfig}
        class="inline-flex items-center gap-2 rounded-lg bg-indigo-600 px-3 py-2 text-sm font-semibold text-white shadow-sm hover:bg-indigo-700 disabled:opacity-60"
        disabled={reloading || loading}
      >
        <Activity size={16} />
        {reloading ? 'Reloading...' : 'Reload config'}
      </button>
      <a
        href="/catalog"
        class="inline-flex items-center gap-2 rounded-lg border border-indigo-200 bg-indigo-50 px-3 py-2 text-sm font-semibold text-indigo-700 hover:bg-indigo-100"
      >
        <Server size={16} />
        Open Catalog
      </a>
    </div>
  </header>

  {#if actionMessage}
    <div class="bg-emerald-50 border-l-4 border-emerald-400 p-4 rounded-md">
      <p class="text-sm text-emerald-700 font-medium">{actionMessage}</p>
    </div>
  {/if}
  {#if actionError}
    <div class="bg-red-50 border-l-4 border-red-400 p-4 rounded-md">
      <p class="text-sm text-red-700 font-medium">{actionError}</p>
    </div>
  {/if}

  {#if loading}
    <div class="flex items-center justify-center py-20">
      <Loader2 class="animate-spin text-indigo-600 mr-2" size={32} />
      <span class="text-lg font-medium text-gray-600">Loading your data...</span>
    </div>
  {:else if error}
    <div class="bg-red-50 border-l-4 border-red-400 p-4 rounded-md">
      <div class="flex">
        <AlertCircle class="text-red-400 h-5 w-5" />
        <div class="ml-3">
          <p class="text-sm text-red-700">{error}</p>
        </div>
      </div>
    </div>
  {:else}
    <div class="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4">
      <a href="/servers" class="group">
        <div class="bg-white rounded-xl border border-gray-200 p-5 shadow-sm transition hover:-translate-y-0.5 hover:border-indigo-200 hover:shadow-md">
          <div class="flex items-center justify-between">
            <span class="text-sm font-semibold text-gray-600 group-hover:text-indigo-700">Configured servers</span>
            <Server size={18} class="text-indigo-600" />
          </div>
          <div class="mt-3 text-3xl font-bold text-gray-900">{configuredServers.length}</div>
        </div>
      </a>
      <a href="/servers" class="group">
        <div class="bg-white rounded-xl border border-gray-200 p-5 shadow-sm transition hover:-translate-y-0.5 hover:border-emerald-200 hover:shadow-md">
          <div class="flex items-center justify-between">
            <span class="text-sm font-semibold text-gray-600 group-hover:text-emerald-700">Running servers</span>
            <Activity size={18} class="text-emerald-500" />
          </div>
          <div class="mt-3 text-3xl font-bold text-gray-900">{backends.length}</div>
        </div>
      </a>
      <a href="/tools" class="group">
        <div class="bg-white rounded-xl border border-gray-200 p-5 shadow-sm transition hover:-translate-y-0.5 hover:border-indigo-200 hover:shadow-md">
          <div class="flex items-center justify-between">
            <span class="text-sm font-semibold text-gray-600 group-hover:text-indigo-700">Registered tools</span>
            <Wrench size={18} class="text-indigo-600" />
          </div>
          <div class="mt-3 text-3xl font-bold text-gray-900">{tools.length}</div>
        </div>
      </a>
      <a href="/clients" class="group">
        <div class="bg-white rounded-xl border border-gray-200 p-5 shadow-sm transition hover:-translate-y-0.5 hover:border-indigo-200 hover:shadow-md">
          <div class="flex items-center justify-between">
            <span class="text-sm font-semibold text-gray-600 group-hover:text-indigo-700">Active clients</span>
            <Users size={18} class="text-indigo-600" />
          </div>
          <div class="mt-3 text-3xl font-bold text-gray-900">{clients.length}</div>
        </div>
      </a>
    </div>

    <div class="grid gap-6 lg:grid-cols-3">
      <section class="bg-white shadow-sm rounded-xl border border-gray-200 overflow-hidden lg:col-span-2">
        <div class="px-6 py-5 border-b border-gray-200 bg-gray-50 flex items-center justify-between">
          <div class="flex items-center">
            <Server class="text-indigo-600 mr-3" size={20} />
            <h2 class="text-lg font-semibold text-gray-900">Server health</h2>
          </div>
          <span class="text-xs text-gray-500">Updated {lastUpdatedLabel}</span>
        </div>
        <div class="px-6 py-4">
          {#if serverRows.length === 0}
            <p class="text-gray-500 text-sm py-4 italic">No servers configured yet.</p>
          {:else}
            <table class="min-w-full divide-y divide-gray-200">
              <thead class="bg-gray-50">
                <tr>
                  <th scope="col" class="px-2 py-3 text-left text-xs font-semibold text-gray-500 uppercase tracking-wider">Server</th>
                  <th scope="col" class="px-2 py-3 text-left text-xs font-semibold text-gray-500 uppercase tracking-wider">Transport</th>
                  <th scope="col" class="px-2 py-3 text-left text-xs font-semibold text-gray-500 uppercase tracking-wider">Status</th>
                  <th scope="col" class="px-2 py-3 text-left text-xs font-semibold text-gray-500 uppercase tracking-wider">Detail</th>
                </tr>
              </thead>
              <tbody class="divide-y divide-gray-200">
                {#each serverRows as row}
                  <tr class="hover:bg-gray-50 transition-colors">
                    <td class="px-2 py-3 text-sm font-semibold text-gray-900">{row.name}</td>
                    <td class="px-2 py-3 text-sm text-gray-600">{row.transport}</td>
                    <td class="px-2 py-3 text-sm">
                      <span class={`px-2.5 py-0.5 rounded-full text-xs font-semibold ${statusClass(row.status)}`}>
                        {statusLabel(row.status)}
                      </span>
                    </td>
                    <td class="px-2 py-3 text-xs text-gray-500 font-mono break-all">
                      {row.detail || '—'}
                    </td>
                  </tr>
                {/each}
              </tbody>
            </table>
          {/if}
        </div>
      </section>

      <div class="space-y-6">
        <section class="bg-white shadow-sm rounded-xl border border-gray-200 p-5">
          <div class="flex items-center gap-2 text-sm font-semibold text-gray-700">
            <Settings size={16} class="text-indigo-500" />
            System settings
          </div>
          <dl class="mt-4 space-y-3 text-sm text-gray-600">
            <div class="flex items-center justify-between">
              <dt>HTTP</dt>
              <dd class="font-semibold text-gray-900">{httpEndpoint}</dd>
            </div>
            <div class="flex items-center justify-between">
              <dt>Web UI</dt>
              <dd class="font-semibold text-gray-900">{webSettings.enabled ? 'Enabled' : 'Disabled'}</dd>
            </div>
            <div class="flex items-center justify-between">
              <dt>STDIO</dt>
              <dd class="font-semibold text-gray-900">{stdioSettings.enabled ? 'Enabled' : 'Disabled'}</dd>
            </div>
            <div class="flex items-center justify-between">
              <dt>Auth</dt>
              <dd class="flex items-center gap-3">
                <span class="text-sm font-semibold text-gray-900">
                  {authSettings.enabled ? 'Enabled' : 'Disabled'}
                </span>
                <button
                  type="button"
                  role="switch"
                  aria-label="Toggle authentication"
                  aria-checked={authSettings.enabled}
                  on:click={handleAuthToggle}
                  class={`relative inline-flex h-6 w-11 items-center rounded-full transition-colors ${
                    authSettings.enabled ? 'bg-emerald-500' : 'bg-gray-300'
                  }`}
                  disabled={authSaving}
                >
                  <span
                    class={`inline-block h-4 w-4 transform rounded-full bg-white transition-transform ${
                      authSettings.enabled ? 'translate-x-6' : 'translate-x-1'
                    }`}
                  ></span>
                </button>
              </dd>
            </div>
            <div class="flex items-center justify-between">
              <dt>Namespace</dt>
              <dd class="font-semibold text-gray-900">{configData?.settings?.namespace_strategy || 'prefix'}</dd>
            </div>
          </dl>
          {#if showAuthForm}
            <div class="mt-5 rounded-lg border border-indigo-100 bg-indigo-50 p-4">
              <div class="text-sm font-semibold text-indigo-700">Set admin credentials</div>
              <p class="mt-1 text-xs text-indigo-600">
                Enter a username and password to enable authentication for the API and web UI.
              </p>
              <div class="mt-4 grid grid-cols-1 gap-3">
                <div>
                  <label for="auth-username" class="block text-xs font-semibold text-gray-600">Username</label>
                  <input
                    id="auth-username"
                    type="text"
                    value={authForm.username}
                    on:input={(event) => authForm = { ...authForm, username: event.target.value }}
                    class="mt-1 w-full rounded-lg border border-gray-300 px-3 py-2 text-sm shadow-sm"
                  />
                </div>
                <div>
                  <label for="auth-password" class="block text-xs font-semibold text-gray-600">Password</label>
                  <input
                    id="auth-password"
                    type="password"
                    value={authForm.password}
                    on:input={(event) => authForm = { ...authForm, password: event.target.value }}
                    class="mt-1 w-full rounded-lg border border-gray-300 px-3 py-2 text-sm shadow-sm"
                  />
                </div>
                <div>
                  <label for="auth-confirm" class="block text-xs font-semibold text-gray-600">Confirm password</label>
                  <input
                    id="auth-confirm"
                    type="password"
                    value={authForm.confirm}
                    on:input={(event) => authForm = { ...authForm, confirm: event.target.value }}
                    class="mt-1 w-full rounded-lg border border-gray-300 px-3 py-2 text-sm shadow-sm"
                  />
                </div>
              </div>
              {#if authFormError}
                <div class="mt-3 text-xs font-semibold text-red-600">{authFormError}</div>
              {/if}
              <div class="mt-4 flex flex-wrap gap-2">
                <button
                  type="button"
                  on:click={handleEnableAuth}
                  class="inline-flex items-center gap-2 rounded-lg bg-indigo-600 px-3 py-2 text-sm font-semibold text-white hover:bg-indigo-700 disabled:opacity-60"
                  disabled={authSaving}
                >
                  {authSaving ? 'Saving...' : 'Enable auth'}
                </button>
                <button
                  type="button"
                  on:click={() => { showAuthForm = false; authFormError = ''; }}
                  class="inline-flex items-center gap-2 rounded-lg border border-gray-300 px-3 py-2 text-sm font-semibold text-gray-700 hover:bg-white"
                  disabled={authSaving}
                >
                  Cancel
                </button>
              </div>
            </div>
          {/if}
        </section>

        <section class="bg-white shadow-sm rounded-xl border border-gray-200 p-5">
          <div class="flex items-center gap-2 text-sm font-semibold text-gray-700">
            <Activity size={16} class="text-indigo-500" />
            Quick actions
          </div>
          <div class="mt-4 flex flex-col gap-2">
            <a
              href="/servers"
              class="inline-flex items-center justify-between rounded-lg border border-gray-200 px-3 py-2 text-sm font-semibold text-gray-700 hover:bg-gray-50"
            >
              Manage servers
              <span class="text-xs text-gray-400">/servers</span>
            </a>
            <a
              href="/catalog"
              class="inline-flex items-center justify-between rounded-lg border border-gray-200 px-3 py-2 text-sm font-semibold text-gray-700 hover:bg-gray-50"
            >
              Browse catalog
              <span class="text-xs text-gray-400">/catalog</span>
            </a>
            <a
              href="/clients"
              class="inline-flex items-center justify-between rounded-lg border border-gray-200 px-3 py-2 text-sm font-semibold text-gray-700 hover:bg-gray-50"
            >
              View clients
              <span class="text-xs text-gray-400">/clients</span>
            </a>
            <button
              type="button"
              on:click={handleReloadConfig}
              class="inline-flex items-center justify-between rounded-lg border border-indigo-200 bg-indigo-50 px-3 py-2 text-sm font-semibold text-indigo-700 hover:bg-indigo-100"
              disabled={reloading}
            >
              Reload config
              <span class="text-xs">{reloading ? '...' : 'POST /api/config/reload'}</span>
            </button>
          </div>
        </section>
      </div>
    </div>

    <div class="grid gap-6 lg:grid-cols-2">
      <section class="bg-white shadow-sm rounded-xl border border-gray-200 overflow-hidden">
        <div class="px-6 py-5 border-b border-gray-200 bg-gray-50 flex items-center">
          <Users class="text-indigo-600 mr-3" size={20} />
          <h2 class="text-lg font-semibold text-gray-900">Recent client activity</h2>
        </div>
        <div class="px-6 py-4">
          {#if recentClients.length === 0}
            <p class="text-gray-500 text-sm py-4 italic">No client activity yet.</p>
          {:else}
            <ul class="divide-y divide-gray-100">
              {#each recentClients as client}
                <li class="py-3">
                  <div class="flex items-center justify-between gap-4">
                    <div>
                      <div class="text-sm font-semibold text-gray-900">
                        {client.profile || 'Anonymous'}
                      </div>
                      <div class="text-xs text-gray-500 font-mono break-all">
                        {formatEndpoint(client)}
                      </div>
                    </div>
                    <div class="text-xs text-gray-500 text-right">
                      {formatLastRequest(client.last_request_ms)}
                    </div>
                  </div>
                </li>
              {/each}
            </ul>
          {/if}
        </div>
      </section>

      <section class="bg-white shadow-sm rounded-xl border border-gray-200 overflow-hidden">
        <div class="px-6 py-5 border-b border-gray-200 bg-gray-50 flex items-center">
          <AlertTriangle class="text-amber-500 mr-3" size={20} />
          <h2 class="text-lg font-semibold text-gray-900">Issues & warnings</h2>
        </div>
        <div class="px-6 py-4">
          {#if issueRows.length === 0}
            <p class="text-gray-500 text-sm py-4 italic">No issues detected.</p>
          {:else}
            <ul class="divide-y divide-gray-100">
              {#each issueRows as issue}
                <li class="py-3 flex items-center justify-between">
                  <div>
                    <div class="text-sm font-semibold text-gray-900">{issue.name}</div>
                    <div class="text-xs text-gray-500">{issue.transport}</div>
                  </div>
                  <span class={`px-2.5 py-0.5 rounded-full text-xs font-semibold ${statusClass(issue.status)}`}>
                    {statusLabel(issue.status)}
                  </span>
                </li>
              {/each}
            </ul>
          {/if}
        </div>
      </section>
    </div>

  {/if}
</div>
