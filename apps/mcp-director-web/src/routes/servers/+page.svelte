<script lang="ts">
    import { onMount } from 'svelte';
    import { getBackends, getBackendStatus, getCatalog, getConfig, updateConfig } from '$lib/api';
    import { addToast } from '$lib/toast';
    import { Server, Plus, Trash2, Globe, Terminal, Activity, AlertCircle, Loader2, Pencil } from 'lucide-svelte';

    let servers = [];
    let loading = true;
    let error = '';
    let configData = null;
    let newServer = { name: '', transport: 'subprocess', command: '', args: '', url: '' };
    let editingName = '';
    let editServer = { name: '', transport: 'subprocess', command: '', args: '', url: '' };
    let newEnvRows = [{ key: '', value: '' }];
    let editEnvRows = [{ key: '', value: '' }];
    let catalogById = {};
    let newParamValues = {};
    let editParamValues = {};
    let newCatalogParams = [];
    let editCatalogParams = [];

    $: runningCount = servers.filter((server) => server.status !== 'stopped').length;

    const SUPPORTED_PARAM_PREFIXES = ['/env', '/args', '/command', '/url'];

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

    function envRowsFromMap(env) {
        const rows = Object.entries(env || {}).map(([key, value]) => ({ key, value }));
        return rows.length > 0 ? rows : [{ key: '', value: '' }];
    }

    function envMapFromRows(rows) {
        return (rows || [])
            .map((row) => ({ key: row.key.trim(), value: row.value ?? '' }))
            .filter((row) => row.key.length > 0)
            .reduce((acc, row) => {
                acc[row.key] = row.value;
                return acc;
            }, {});
    }

    function updateEnvRow(target, index, field, value) {
        const rows = [...(target === 'new' ? newEnvRows : editEnvRows)];
        rows[index] = { ...rows[index], [field]: value };
        if (target === 'new') {
            newEnvRows = rows;
        } else {
            editEnvRows = rows;
        }
    }

    function addEnvRow(target) {
        const rows = [...(target === 'new' ? newEnvRows : editEnvRows), { key: '', value: '' }];
        if (target === 'new') {
            newEnvRows = rows;
        } else {
            editEnvRows = rows;
        }
    }

    function removeEnvRow(target, index) {
        const rows = [...(target === 'new' ? newEnvRows : editEnvRows)];
        rows.splice(index, 1);
        if (rows.length === 0) {
            rows.push({ key: '', value: '' });
        }
        if (target === 'new') {
            newEnvRows = rows;
        } else {
            editEnvRows = rows;
        }
    }

    function buildServerConfig(form, envRows) {
        const config = { transport: form.transport, env: envMapFromRows(envRows) };
        if (form.transport === 'subprocess') {
            config.command = form.command;
            config.args = form.args.split(' ').filter((arg) => arg);
        } else {
            config.url = form.url;
        }
        return config;
    }

    function decodePointerSegment(segment) {
        return segment.replace(/~1/g, '/').replace(/~0/g, '~');
    }

    function getByPointer(target, pointer) {
        if (!pointer || !pointer.startsWith('/')) {
            return undefined;
        }
        const parts = pointer.split('/').slice(1).map(decodePointerSegment);
        let current = target;
        for (const key of parts) {
            if (current === null || current === undefined) {
                return undefined;
            }
            if (Array.isArray(current)) {
                const index = Number(key);
                if (Number.isNaN(index)) {
                    return undefined;
                }
                current = current[index];
            } else {
                current = current[key];
            }
        }
        return current;
    }

    function setByPointer(target, pointer, value) {
        if (!pointer || !pointer.startsWith('/')) {
            return;
        }
        const parts = pointer.split('/').slice(1).map(decodePointerSegment);
        let current = target;
        for (let i = 0; i < parts.length; i += 1) {
            const key = parts[i];
            const isLast = i === parts.length - 1;
            const nextKey = parts[i + 1];
            if (isLast) {
                if (Array.isArray(current)) {
                    const index = Number(key);
                    if (!Number.isNaN(index)) {
                        current[index] = value;
                        return;
                    }
                }
                current[key] = value;
                return;
            }
            if (Array.isArray(current)) {
                const index = Number(key);
                if (Number.isNaN(index)) {
                    const shouldBeArray = nextKey && /^\d+$/.test(nextKey);
                    if (!current[key] || typeof current[key] !== 'object') {
                        current[key] = shouldBeArray ? [] : {};
                    }
                    current = current[key];
                    continue;
                }
                const shouldBeArray = nextKey && /^\d+$/.test(nextKey);
                if (!current[index] || typeof current[index] !== 'object') {
                    current[index] = shouldBeArray ? [] : {};
                }
                current = current[index];
                continue;
            }
            const shouldBeArray = nextKey && /^\d+$/.test(nextKey);
            if (!current[key] || typeof current[key] !== 'object') {
                current[key] = shouldBeArray ? [] : {};
            }
            current = current[key];
        }
    }

    function isParamSupported(param) {
        const pointer = param?.target?.pointer;
        if (!pointer) {
            return false;
        }
        return SUPPORTED_PARAM_PREFIXES.some((prefix) => pointer === prefix || pointer.startsWith(`${prefix}/`));
    }

    function defaultParamValue(param) {
        if (param.default !== undefined) {
            return String(param.default);
        }
        if (param.example !== undefined) {
            return String(param.example);
        }
        return '';
    }

    function ensureParamValues(params, current) {
        let next = current;
        for (const param of params) {
            if (!isParamSupported(param)) {
                continue;
            }
            if (next[param.id] === undefined) {
                if (next === current) {
                    next = { ...current };
                }
                next[param.id] = defaultParamValue(param);
            }
        }
        return next;
    }

    function setParamValue(target, paramId, value) {
        if (target === 'new') {
            newParamValues = { ...newParamValues, [paramId]: value };
        } else {
            editParamValues = { ...editParamValues, [paramId]: value };
        }
    }

    function readParamValuesFromConfig(params, config) {
        const values = {};
        for (const param of params) {
            if (!isParamSupported(param)) {
                continue;
            }
            const pointer = param.target?.pointer;
            const existing = getByPointer(config, pointer);
            if (existing !== undefined && existing !== null) {
                values[param.id] = String(existing);
            } else {
                values[param.id] = defaultParamValue(param);
            }
        }
        return values;
    }

    function applyParamValues(config, params, values) {
        for (const param of params) {
            if (!isParamSupported(param)) {
                continue;
            }
            const rawValue = values[param.id];
            if (rawValue === undefined || rawValue === '') {
                continue;
            }
            const formatted = param.target?.format === 'bearer'
                ? `Bearer ${rawValue}`
                : String(rawValue);
            setByPointer(config, param.target.pointer, formatted);
        }
        return config;
    }

    function validateParams(params, values) {
        return params
            .filter((param) => isParamSupported(param) && param.required !== false)
            .filter((param) => !values[param.id]);
    }

    function resolveCatalogConnection(catalogServer, config, transportOverride) {
        if (!catalogServer) {
            return null;
        }
        const connections = catalogServer.connections || [];
        if (connections.length === 0) {
            return null;
        }
        const transport = config?.transport || transportOverride;
        if (transport) {
            const matches = connections.filter((connection) => connection.transport === transport);
            if (config?.transport === 'subprocess' && config.command) {
                const byCommand = matches.find((connection) => connection.command === config.command);
                if (byCommand) {
                    return byCommand;
                }
            }
            if (config?.transport === 'http' && config.url) {
                const byUrl = matches.find((connection) => connection.url === config.url);
                if (byUrl) {
                    return byUrl;
                }
            }
            return matches[0] || connections[0];
        }
        return connections[0];
    }

    async function loadServers() {
        loading = true;
        error = '';
        try {
            const [configResp, backendsResp, catalogResp] = await Promise.all([
                getConfig(),
                getBackends(),
                getCatalog()
            ]);
            if (configResp?.status === 'unauthorized' || backendsResp?.status === 'unauthorized' || catalogResp?.status === 'unauthorized') {
                return;
            }
            if (!configResp || configResp.status !== 'ok') {
                throw new Error(configResp?.message || 'Failed to load configuration');
            }
            configData = configResp.config;
            if (catalogResp?.status === 'ok') {
                const catalogServers = catalogResp.catalog?.servers || [];
                catalogById = catalogServers.reduce((acc, server) => {
                    if (server?.id) {
                        acc[server.id] = server;
                    }
                    return acc;
                }, {});
            } else {
                catalogById = {};
            }
            const configuredServers = configData.servers || {};
            const runningServers = new Set((backendsResp && backendsResp.servers) || []);
            const statusByName = new Map();

            await Promise.all(
                [...runningServers].map(async (name) => {
                    try {
                        const statusResp = await getBackendStatus(name);
                        statusByName.set(name, statusResp.status || 'unknown');
                    } catch (err) {
                        statusByName.set(name, 'unknown');
                    }
                })
            );

            servers = Object.entries(configuredServers).map(([name, config]) => ({
                name,
                config,
                status: runningServers.has(name) ? (statusByName.get(name) || 'unknown') : 'stopped'
            }));
        } catch (e) {
            error = e.message || e.toString();
        } finally {
            loading = false;
        }
    }

    async function handleAdd() {
        if (!configData) {
            addToast('Configuration is not loaded yet.', 'warning');
            return;
        }
        if (configData.servers && configData.servers[newServer.name]) {
            addToast(`Server "${newServer.name}" already exists.`, 'warning');
            return;
        }
        if (newCatalogParams.length > 0) {
            const missing = validateParams(newCatalogParams, newParamValues);
            if (missing.length > 0) {
                addToast(
                    `Fill required parameters: ${missing.map((param) => param.label).join(', ')}`,
                    'warning'
                );
                return;
            }
        }

        const baseConfig = buildServerConfig(newServer, newEnvRows);
        const finalConfig = applyParamValues(baseConfig, newCatalogParams, newParamValues);
        const nextConfig = {
            ...configData,
            servers: {
                ...(configData.servers || {}),
                [newServer.name]: finalConfig
            }
        };

        try {
            const res = await updateConfig(nextConfig);
            if (res?.status === 'unauthorized') {
                return;
            }
            if (res.status !== 'ok') {
                throw new Error(res.message || 'Failed to save server');
            }
            newServer = { name: '', transport: 'subprocess', command: '', args: '', url: '' };
            newEnvRows = [{ key: '', value: '' }];
            newParamValues = {};
            newCatalogParams = [];
            await loadServers();
        } catch (e) {
            addToast(`Error adding server: ${e.message}`, 'error');
        }
    }

    async function handleRemove(name) {
        if (!configData) {
            addToast('Configuration is not loaded yet.', 'warning');
            return;
        }
        if (confirm(`Are you sure you want to remove ${name}?`)) {
            try {
                const { [name]: _removed, ...rest } = configData.servers || {};
                const nextConfig = {
                    ...configData,
                    servers: rest
                };
                const res = await updateConfig(nextConfig);
                if (res?.status === 'unauthorized') {
                    return;
                }
                if (res.status !== 'ok') {
                    throw new Error(res.message || 'Failed to remove server');
                }
                if (editingName === name) {
                    cancelEdit();
                }
                await loadServers();
            } catch (e) {
                addToast(`Error removing server: ${e.message}`, 'error');
            }
        }
    }

    function startEdit(server) {
        editingName = server.name;
        editServer = {
            name: server.name,
            transport: server.config?.transport || 'subprocess',
            command: server.config?.command || '',
            args: (server.config?.args || []).join(' '),
            url: server.config?.url || ''
        };
        editEnvRows = envRowsFromMap(server.config?.env || {});
        const catalogServer = catalogById[server.name];
        const connection = resolveCatalogConnection(catalogServer, server.config, editServer.transport);
        editCatalogParams = connection?.params || [];
        editParamValues = editCatalogParams.length > 0
            ? readParamValuesFromConfig(editCatalogParams, server.config || {})
            : {};
    }

    function cancelEdit() {
        editingName = '';
        editServer = { name: '', transport: 'subprocess', command: '', args: '', url: '' };
        editEnvRows = [{ key: '', value: '' }];
        editParamValues = {};
        editCatalogParams = [];
    }

    async function handleUpdate() {
        if (!configData || !editingName) {
            return;
        }

        if (editCatalogParams.length > 0) {
            const missing = validateParams(editCatalogParams, editParamValues);
            if (missing.length > 0) {
                addToast(
                    `Fill required parameters: ${missing.map((param) => param.label).join(', ')}`,
                    'warning'
                );
                return;
            }
        }

        const baseConfig = buildServerConfig(editServer, editEnvRows);
        const finalConfig = applyParamValues(baseConfig, editCatalogParams, editParamValues);
        const nextConfig = {
            ...configData,
            servers: {
                ...(configData.servers || {}),
                [editingName]: finalConfig
            }
        };

        try {
            const res = await updateConfig(nextConfig);
            if (res?.status === 'unauthorized') {
                return;
            }
            if (res.status !== 'ok') {
                throw new Error(res.message || 'Failed to save server');
            }
            cancelEdit();
            await loadServers();
        } catch (e) {
            addToast(`Error updating server: ${e.message}`, 'error');
        }
    }

    onMount(loadServers);

    $: {
        const catalogServer = catalogById[newServer.name];
        const connection = resolveCatalogConnection(catalogServer, null, newServer.transport);
        newCatalogParams = connection?.params || [];
        newParamValues = ensureParamValues(newCatalogParams, newParamValues);
    }
</script>

<svelte:head>
    <title>Servers | MCP Director</title>
</svelte:head>

<div class="space-y-10">
    <header class="flex justify-between items-end">
        <div>
            <h1 class="text-3xl font-extrabold text-gray-900 tracking-tight">Servers</h1>
            <p class="mt-2 text-sm text-gray-600">Manage your MCP backends and their connectivity.</p>
        </div>
        <div class="flex items-center text-sm font-medium text-gray-500 bg-white px-3 py-1 rounded-full border border-gray-200">
            <Activity size={16} class="text-green-500 mr-2" />
            {runningCount} Running
        </div>
    </header>

    {#if loading && servers.length === 0}
        <div class="flex items-center justify-center py-12">
            <Loader2 class="animate-spin text-indigo-600 mr-2" size={24} />
            <span class="text-gray-600 font-medium">Loading servers...</span>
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
        <!-- Servers Table -->
        <div class="bg-white shadow-sm rounded-xl border border-gray-200 overflow-hidden">
            <table class="min-w-full divide-y divide-gray-200">
                <thead class="bg-gray-50">
                    <tr>
                        <th scope="col" class="px-6 py-3 text-left text-xs font-semibold text-gray-500 uppercase tracking-wider">Server Name</th>
                        <th scope="col" class="px-6 py-3 text-left text-xs font-semibold text-gray-500 uppercase tracking-wider">Status</th>
                        <th scope="col" class="px-6 py-3 text-right text-xs font-semibold text-gray-500 uppercase tracking-wider">Actions</th>
                    </tr>
                </thead>
                <tbody class="bg-white divide-y divide-gray-200">
                    {#each servers as server}
                        <tr class="hover:bg-gray-50 transition-colors">
                            <td class="px-6 py-4 whitespace-nowrap">
                                <div class="flex items-center">
                                    <div class="flex-shrink-0 h-8 w-8 bg-indigo-100 rounded-lg flex items-center justify-center text-indigo-600">
                                        <Server size={18} />
                                    </div>
                                    <div class="ml-4">
                                        <div class="text-sm font-bold text-gray-900">{server.name}</div>
                                        <div class="text-xs text-gray-500">
                                            {server.config?.transport === 'http' ? server.config?.url : server.config?.command}
                                        </div>
                                    </div>
                                </div>
                            </td>
                            <td class="px-6 py-4 whitespace-nowrap">
                                <span class={`px-2.5 py-0.5 inline-flex text-xs leading-5 font-semibold rounded-full ${statusClass(server.status)}`}>
                                    {server.status}
                                </span>
                            </td>
                            <td class="px-6 py-4 whitespace-nowrap text-right text-sm font-medium">
                                <button
                                    on:click={() => startEdit(server)}
                                    class="text-indigo-600 hover:text-indigo-900 p-2 hover:bg-indigo-50 rounded-lg transition-colors"
                                    title="Edit Server"
                                >
                                    <Pencil size={18} />
                                </button>
                                <button
                                    on:click={() => handleRemove(server.name)}
                                    class="text-red-600 hover:text-red-900 p-2 hover:bg-red-50 rounded-lg transition-colors"
                                    title="Remove Server"
                                >
                                    <Trash2 size={18} />
                                </button>
                            </td>
                        </tr>
                    {/each}
                    {#if servers.length === 0}
                        <tr>
                            <td colspan="3" class="px-6 py-10 text-center text-sm text-gray-500 italic">
                                No servers configured. Use the form below to add one.
                            </td>
                        </tr>
                    {/if}
                </tbody>
            </table>
        </div>

        {#if editingName}
            <section class="bg-white shadow-sm rounded-xl border border-gray-200 overflow-hidden max-w-2xl">
                <div class="px-6 py-5 border-b border-gray-200 bg-gray-50 flex items-center justify-between">
                    <div class="flex items-center">
                        <Pencil class="text-indigo-600 mr-3" size={20} />
                        <h2 class="text-lg font-semibold text-gray-900">Edit Server</h2>
                    </div>
                    <span class="text-sm font-medium text-gray-500">{editingName}</span>
                </div>
                <form on:submit|preventDefault={handleUpdate} class="p-6 space-y-5">
                    <div class="grid grid-cols-1 gap-5 sm:grid-cols-2">
                        <div class="col-span-1">
                            <label for="edit-name" class="block text-sm font-medium text-gray-700 mb-1">Server Name</label>
                            <input
                                id="edit-name"
                                value={editServer.name}
                                disabled
                                class="block w-full rounded-lg border-gray-200 bg-gray-50 shadow-sm sm:text-sm p-2.5 border text-gray-500"
                            />
                        </div>
                        <div class="col-span-1">
                            <label for="edit-transport" class="block text-sm font-medium text-gray-700 mb-1">Transport</label>
                            <select
                                id="edit-transport"
                                bind:value={editServer.transport}
                                class="block w-full rounded-lg border-gray-300 shadow-sm focus:ring-indigo-500 focus:border-indigo-500 sm:text-sm p-2.5 border bg-white"
                            >
                                <option value="subprocess" class="text-gray-900">Subprocess</option>
                                <option value="http" class="text-gray-900">HTTP</option>
                            </select>
                        </div>
                    </div>

                    {#if editServer.transport === 'subprocess'}
                        <div class="space-y-4 animate-in fade-in slide-in-from-top-1 duration-200">
                            <div>
                                <label for="edit-command" class="block text-sm font-medium text-gray-700 mb-1 flex items-center">
                                    <Terminal size={14} class="mr-1.5" /> Command
                                </label>
                                <input
                                    id="edit-command"
                                    bind:value={editServer.command}
                                    placeholder="python, node, etc."
                                    required
                                    class="block w-full rounded-lg border-gray-300 shadow-sm focus:ring-indigo-500 focus:border-indigo-500 sm:text-sm p-2.5 border"
                                />
                            </div>
                            <div>
                                <label for="edit-args" class="block text-sm font-medium text-gray-700 mb-1">Arguments</label>
                                <input
                                    id="edit-args"
                                    bind:value={editServer.args}
                                    placeholder="-u myserver.py"
                                    class="block w-full rounded-lg border-gray-300 shadow-sm focus:ring-indigo-500 focus:border-indigo-500 sm:text-sm p-2.5 border"
                                />
                            </div>
                        </div>
                    {:else}
                        <div class="animate-in fade-in slide-in-from-top-1 duration-200">
                            <label for="edit-url" class="block text-sm font-medium text-gray-700 mb-1 flex items-center">
                                <Globe size={14} class="mr-1.5" /> Server URL
                            </label>
                            <input
                                id="edit-url"
                                type="url"
                                bind:value={editServer.url}
                                placeholder="http://localhost:8080/mcp"
                                required
                                class="block w-full rounded-lg border-gray-300 shadow-sm focus:ring-indigo-500 focus:border-indigo-500 sm:text-sm p-2.5 border"
                            />
                        </div>
                    {/if}

                    {#if editCatalogParams.length > 0}
                        <div class="space-y-3">
                            <div class="flex items-center justify-between">
                                <span class="text-sm font-medium text-gray-700">Catalog parameters</span>
                            </div>
                            <div class="grid grid-cols-1 gap-4 sm:grid-cols-2">
                                {#each editCatalogParams as param}
                                    {#if isParamSupported(param)}
                                        <div class="space-y-1">
                                        <label for={`edit-param-${param.id}`} class="block text-sm font-medium text-gray-700">
                                            {param.label}
                                            {#if param.required !== false}
                                                <span class="text-red-500">*</span>
                                            {/if}
                                        </label>
                                        {#if param.enum?.length}
                                            <select
                                                id={`edit-param-${param.id}`}
                                                value={editParamValues[param.id] ?? defaultParamValue(param)}
                                                on:change={(event) => setParamValue('edit', param.id, event.target.value)}
                                                class="w-full rounded-lg border border-gray-300 px-3 py-2 text-sm shadow-sm"
                                            >
                                                    <option value="">Select...</option>
                                                    {#each param.enum as option}
                                                        <option value={String(option)}>{String(option)}</option>
                                                    {/each}
                                                </select>
                                        {:else if param.type === 'boolean'}
                                            <select
                                                id={`edit-param-${param.id}`}
                                                value={editParamValues[param.id] ?? defaultParamValue(param)}
                                                on:change={(event) => setParamValue('edit', param.id, event.target.value)}
                                                class="w-full rounded-lg border border-gray-300 px-3 py-2 text-sm shadow-sm"
                                            >
                                                    <option value="">Select...</option>
                                                    <option value="true">true</option>
                                                    <option value="false">false</option>
                                                </select>
                                        {:else}
                                            <input
                                                id={`edit-param-${param.id}`}
                                                type={param.sensitive ? 'password' : (param.type === 'number' || param.type === 'integer' ? 'number' : 'text')}
                                                value={editParamValues[param.id] ?? defaultParamValue(param)}
                                                on:input={(event) => setParamValue('edit', param.id, event.target.value)}
                                                placeholder={param.example ? String(param.example) : ''}
                                                    class="w-full rounded-lg border border-gray-300 px-3 py-2 text-sm shadow-sm"
                                                />
                                            {/if}
                                            {#if param.description}
                                                <p class="text-xs text-gray-500">{param.description}</p>
                                            {/if}
                                        </div>
                                    {/if}
                                {/each}
                            </div>
                        </div>
                    {/if}

                    <div class="space-y-3">
                        <div class="flex items-center justify-between">
                            <span class="text-sm font-medium text-gray-700">Parameters (env)</span>
                            <button
                                type="button"
                                on:click={() => addEnvRow('edit')}
                                class="inline-flex items-center gap-1 text-xs font-semibold text-indigo-600 hover:text-indigo-700"
                            >
                                <Plus size={14} />
                                Add param
                            </button>
                        </div>
                        {#each editEnvRows as row, index}
                            <div class="grid grid-cols-1 gap-3 sm:grid-cols-[1fr,1fr,auto] sm:items-center">
                                <input
                                    value={row.key}
                                    on:input={(event) => updateEnvRow('edit', index, 'key', event.target.value)}
                                    placeholder="ENV_KEY"
                                    class="w-full rounded-lg border border-gray-300 px-3 py-2 text-sm shadow-sm"
                                />
                                <input
                                    value={row.value}
                                    on:input={(event) => updateEnvRow('edit', index, 'value', event.target.value)}
                                    placeholder="value"
                                    class="w-full rounded-lg border border-gray-300 px-3 py-2 text-sm shadow-sm"
                                />
                                <button
                                    type="button"
                                    on:click={() => removeEnvRow('edit', index)}
                                    class="inline-flex items-center justify-center rounded-lg border border-gray-200 p-2 text-red-600 hover:bg-red-50"
                                    title="Remove param"
                                >
                                    <Trash2 size={16} />
                                </button>
                            </div>
                        {/each}
                    </div>

                    <div class="pt-2 flex flex-col sm:flex-row gap-3">
                        <button
                            type="submit"
                            class="w-full sm:w-auto inline-flex justify-center items-center py-2.5 px-6 border border-transparent shadow-sm text-sm font-bold rounded-lg text-white bg-indigo-600 hover:bg-indigo-700 focus:outline-none focus:ring-2 focus:ring-offset-2 focus:ring-indigo-500 transition-colors"
                        >
                            Save Changes
                        </button>
                        <button
                            type="button"
                            on:click={cancelEdit}
                            class="w-full sm:w-auto inline-flex justify-center items-center py-2.5 px-6 border border-gray-300 shadow-sm text-sm font-semibold rounded-lg text-gray-700 bg-white hover:bg-gray-50 focus:outline-none focus:ring-2 focus:ring-offset-2 focus:ring-indigo-500 transition-colors"
                        >
                            Cancel
                        </button>
                    </div>
                </form>
            </section>
        {/if}

        <!-- Add Server Form -->
        <section class="bg-white shadow-sm rounded-xl border border-gray-200 overflow-hidden max-w-2xl">
            <div class="px-6 py-5 border-b border-gray-200 bg-gray-50 flex items-center">
                <Plus class="text-indigo-600 mr-3" size={20} />
                <h2 class="text-lg font-semibold text-gray-900">Add New Server</h2>
            </div>
            <form on:submit|preventDefault={handleAdd} class="p-6 space-y-5">
                <div class="grid grid-cols-1 gap-5 sm:grid-cols-2">
                    <div class="col-span-1">
                        <label for="add-name" class="block text-sm font-medium text-gray-700 mb-1">Server Name</label>
                        <input
                            id="add-name"
                            bind:value={newServer.name}
                            placeholder="e.g. My Backend"
                            required
                            class="block w-full rounded-lg border-gray-300 shadow-sm focus:ring-indigo-500 focus:border-indigo-500 sm:text-sm p-2.5 border"
                        />
                    </div>
                    <div class="col-span-1">
                        <label for="add-transport" class="block text-sm font-medium text-gray-700 mb-1">Transport</label>
                        <select
                            id="add-transport"
                            bind:value={newServer.transport}
                            class="block w-full rounded-lg border-gray-300 shadow-sm focus:ring-indigo-500 focus:border-indigo-500 sm:text-sm p-2.5 border bg-white"
                        >
                            <option value="subprocess" class="text-gray-900">Subprocess</option>
                            <option value="http" class="text-gray-900">HTTP</option>
                        </select>
                    </div>
                </div>

                {#if newServer.transport === 'subprocess'}
                    <div class="space-y-4 animate-in fade-in slide-in-from-top-1 duration-200">
                        <div>
                            <label for="add-command" class="block text-sm font-medium text-gray-700 mb-1 flex items-center">
                                <Terminal size={14} class="mr-1.5" /> Command
                            </label>
                            <input
                                id="add-command"
                                bind:value={newServer.command}
                                placeholder="python, node, etc."
                                required
                                class="block w-full rounded-lg border-gray-300 shadow-sm focus:ring-indigo-500 focus:border-indigo-500 sm:text-sm p-2.5 border"
                            />
                        </div>
                        <div>
                            <label for="add-args" class="block text-sm font-medium text-gray-700 mb-1">Arguments</label>
                            <input
                                id="add-args"
                                bind:value={newServer.args}
                                placeholder="-u myserver.py"
                                class="block w-full rounded-lg border-gray-300 shadow-sm focus:ring-indigo-500 focus:border-indigo-500 sm:text-sm p-2.5 border"
                            />
                        </div>
                    </div>
                {:else}
                    <div class="animate-in fade-in slide-in-from-top-1 duration-200">
                        <label for="add-url" class="block text-sm font-medium text-gray-700 mb-1 flex items-center">
                            <Globe size={14} class="mr-1.5" /> Server URL
                        </label>
                        <input
                            id="add-url"
                            type="url"
                            bind:value={newServer.url}
                            placeholder="http://localhost:8080/mcp"
                            required
                            class="block w-full rounded-lg border-gray-300 shadow-sm focus:ring-indigo-500 focus:border-indigo-500 sm:text-sm p-2.5 border"
                        />
                    </div>
                {/if}

                {#if newCatalogParams.length > 0}
                    <div class="space-y-3">
                        <div class="flex items-center justify-between">
                            <span class="text-sm font-medium text-gray-700">Catalog parameters</span>
                        </div>
                        <div class="grid grid-cols-1 gap-4 sm:grid-cols-2">
                            {#each newCatalogParams as param}
                                {#if isParamSupported(param)}
                                    <div class="space-y-1">
                                        <label for={`new-param-${param.id}`} class="block text-sm font-medium text-gray-700">
                                            {param.label}
                                            {#if param.required !== false}
                                                <span class="text-red-500">*</span>
                                            {/if}
                                        </label>
                                        {#if param.enum?.length}
                                            <select
                                                id={`new-param-${param.id}`}
                                                value={newParamValues[param.id] ?? defaultParamValue(param)}
                                                on:change={(event) => setParamValue('new', param.id, event.target.value)}
                                                class="w-full rounded-lg border border-gray-300 px-3 py-2 text-sm shadow-sm"
                                            >
                                                <option value="">Select...</option>
                                                {#each param.enum as option}
                                                    <option value={String(option)}>{String(option)}</option>
                                                {/each}
                                            </select>
                                        {:else if param.type === 'boolean'}
                                            <select
                                                id={`new-param-${param.id}`}
                                                value={newParamValues[param.id] ?? defaultParamValue(param)}
                                                on:change={(event) => setParamValue('new', param.id, event.target.value)}
                                                class="w-full rounded-lg border border-gray-300 px-3 py-2 text-sm shadow-sm"
                                            >
                                                <option value="">Select...</option>
                                                <option value="true">true</option>
                                                <option value="false">false</option>
                                            </select>
                                        {:else}
                                            <input
                                                id={`new-param-${param.id}`}
                                                type={param.sensitive ? 'password' : (param.type === 'number' || param.type === 'integer' ? 'number' : 'text')}
                                                value={newParamValues[param.id] ?? defaultParamValue(param)}
                                                on:input={(event) => setParamValue('new', param.id, event.target.value)}
                                                placeholder={param.example ? String(param.example) : ''}
                                                class="w-full rounded-lg border border-gray-300 px-3 py-2 text-sm shadow-sm"
                                            />
                                        {/if}
                                        {#if param.description}
                                            <p class="text-xs text-gray-500">{param.description}</p>
                                        {/if}
                                    </div>
                                {/if}
                            {/each}
                        </div>
                    </div>
                {/if}

                <div class="space-y-3">
                    <div class="flex items-center justify-between">
                        <span class="text-sm font-medium text-gray-700">Parameters (env)</span>
                        <button
                            type="button"
                            on:click={() => addEnvRow('new')}
                            class="inline-flex items-center gap-1 text-xs font-semibold text-indigo-600 hover:text-indigo-700"
                        >
                            <Plus size={14} />
                            Add param
                        </button>
                    </div>
                    {#each newEnvRows as row, index}
                        <div class="grid grid-cols-1 gap-3 sm:grid-cols-[1fr,1fr,auto] sm:items-center">
                            <input
                                value={row.key}
                                on:input={(event) => updateEnvRow('new', index, 'key', event.target.value)}
                                placeholder="ENV_KEY"
                                class="w-full rounded-lg border border-gray-300 px-3 py-2 text-sm shadow-sm"
                            />
                            <input
                                value={row.value}
                                on:input={(event) => updateEnvRow('new', index, 'value', event.target.value)}
                                placeholder="value"
                                class="w-full rounded-lg border border-gray-300 px-3 py-2 text-sm shadow-sm"
                            />
                            <button
                                type="button"
                                on:click={() => removeEnvRow('new', index)}
                                class="inline-flex items-center justify-center rounded-lg border border-gray-200 p-2 text-red-600 hover:bg-red-50"
                                title="Remove param"
                            >
                                <Trash2 size={16} />
                            </button>
                        </div>
                    {/each}
                </div>

                <div class="pt-2">
                    <button
                        type="submit"
                        class="w-full sm:w-auto inline-flex justify-center items-center py-2.5 px-6 border border-transparent shadow-sm text-sm font-bold rounded-lg text-white bg-indigo-600 hover:bg-indigo-700 focus:outline-none focus:ring-2 focus:ring-offset-2 focus:ring-indigo-500 transition-colors"
                    >
                        <Plus size={18} class="mr-2" />
                        Add Server
                    </button>
                </div>
            </form>
        </section>
    {/if}
</div>
