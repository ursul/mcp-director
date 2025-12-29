<script lang="ts">
    import { onMount } from 'svelte';
    import { getCatalog, getConfig, updateConfig } from '$lib/api';
    import { addToast } from '$lib/toast';
    import { Search, Filter, Tag, Plus, AlertCircle, Loader2, Server } from 'lucide-svelte';

    const PAGE_SIZE = 50;

    let loading = true;
    let error = '';
    let catalogServers = [];
    let searchIndex = {};
    let configData = null;

    let query = '';
    let selectedCategory = 'all';
    let selectedTags = [];
    let page = 1;

    let connectionSelection = {};
    let paramValues = {};
    let adding = {};

    function buildSearchIndex(servers) {
        const index = {};
        for (const server of servers) {
            if (!server?.id) {
                continue;
            }
            index[server.id] = JSON.stringify(server).toLowerCase();
        }
        searchIndex = index;
    }

    function initSelections(servers) {
        const selections = {};
        const values = {};
        for (const server of servers) {
            if (!server?.id || !Array.isArray(server.connections) || server.connections.length === 0) {
                continue;
            }
            selections[server.id] = server.connections[0].id;
            for (const connection of server.connections) {
                const params = Array.isArray(connection.params) ? connection.params : [];
                if (params.length === 0) {
                    continue;
                }
                const defaults = {};
                for (const param of params) {
                    if (param.default !== undefined) {
                        defaults[param.id] = String(param.default);
                    } else if (param.example !== undefined) {
                        defaults[param.id] = String(param.example);
                    } else {
                        defaults[param.id] = '';
                    }
                }
                values[server.id] = { ...(values[server.id] || {}), [connection.id]: defaults };
            }
        }
        connectionSelection = selections;
        paramValues = values;
    }

    function handleSearchInput(event) {
        query = event.target.value;
        page = 1;
    }

    function setCategoryFilter(value) {
        selectedCategory = value;
        page = 1;
    }

    function toggleTag(tag) {
        if (selectedTags.includes(tag)) {
            selectedTags = selectedTags.filter((t) => t !== tag);
        } else {
            selectedTags = [...selectedTags, tag];
        }
        page = 1;
    }

    function setConnectionSelection(serverId, connectionId) {
        connectionSelection = { ...connectionSelection, [serverId]: connectionId };
    }

    function setParamValue(serverId, connectionId, paramId, value) {
        const serverParams = paramValues[serverId] || {};
        const connectionParams = serverParams[connectionId] || {};
        paramValues = {
            ...paramValues,
            [serverId]: {
                ...serverParams,
                [connectionId]: {
                    ...connectionParams,
                    [paramId]: value
                }
            }
        };
    }

    function decodePointerSegment(segment) {
        return segment.replace(/~1/g, '/').replace(/~0/g, '~');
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

    function applyParams(connection, serverId, connectionId) {
        const clone = JSON.parse(JSON.stringify(connection));
        const params = Array.isArray(connection.params) ? connection.params : [];
        if (params.length === 0) {
            return clone;
        }
        for (const param of params) {
            const stored = paramValues?.[serverId]?.[connectionId]?.[param.id];
            let rawValue = stored;
            if (rawValue === undefined) {
                if (param.default !== undefined) {
                    rawValue = String(param.default);
                } else if (param.example !== undefined) {
                    rawValue = String(param.example);
                } else {
                    rawValue = '';
                }
            }
            const formatted = param.target?.format === 'bearer' && rawValue
                ? `Bearer ${rawValue}`
                : String(rawValue);
            if (param.target?.pointer) {
                setByPointer(clone, param.target.pointer, formatted);
            }
        }
        return clone;
    }

    function buildServerConfig(connection) {
        const base = {
            transport: connection.transport,
            env: connection.env || {}
        };
        if (connection.transport === 'subprocess') {
            return {
                ...base,
                command: connection.command || '',
                args: Array.isArray(connection.args) ? connection.args : []
            };
        }
        return {
            ...base,
            url: connection.url || ''
        };
    }

    function getSelectedConnection(server) {
        const selectedId = connectionSelection[server.id] || server.connections?.[0]?.id;
        return server.connections?.find((connection) => connection.id === selectedId) || server.connections?.[0];
    }

    function hasExtras(connection) {
        const hasHeaders = connection?.headers && Object.keys(connection.headers).length > 0;
        const hasQuery = connection?.query && Object.keys(connection.query).length > 0;
        return Boolean(hasHeaders || hasQuery);
    }

    function isConfigured(serverId) {
        return Boolean(configData?.servers?.[serverId]);
    }

    function getParamValue(serverId, connectionId, param) {
        const stored = paramValues?.[serverId]?.[connectionId]?.[param.id];
        if (stored !== undefined) {
            return stored;
        }
        if (param.default !== undefined) {
            return String(param.default);
        }
        if (param.example !== undefined) {
            return String(param.example);
        }
        return '';
    }

    function validateParams(connection, serverId, connectionId) {
        const params = Array.isArray(connection.params) ? connection.params : [];
        const missing = params
            .filter((param) => param.required !== false)
            .filter((param) => !getParamValue(serverId, connectionId, param));
        return missing;
    }

    async function handleAdd(server) {
        if (!configData) {
            addToast('Configuration is not loaded yet.', 'warning');
            return;
        }
        if (isConfigured(server.id)) {
            addToast(`Server "${server.id}" already exists.`, 'warning');
            return;
        }
        const selected = getSelectedConnection(server);
        if (!selected) {
            addToast('No connection options available for this server.', 'warning');
            return;
        }
        const missingParams = validateParams(selected, server.id, selected.id);
        if (missingParams.length > 0) {
            addToast(
                `Fill required parameters: ${missingParams.map((param) => param.label).join(', ')}`,
                'warning'
            );
            return;
        }

        adding = { ...adding, [server.id]: true };
        try {
            const prepared = applyParams(selected, server.id, selected.id);
            const serverConfig = buildServerConfig(prepared);
            if (serverConfig.transport === 'subprocess' && !serverConfig.command) {
                throw new Error('Missing command for subprocess server.');
            }
            if (serverConfig.transport === 'http' && !serverConfig.url) {
                throw new Error('Missing URL for HTTP server.');
            }
            const nextConfig = {
                ...configData,
                servers: {
                    ...(configData.servers || {}),
                    [server.id]: serverConfig
                }
            };
            const res = await updateConfig(nextConfig);
            if (res?.status === 'unauthorized') {
                return;
            }
            if (!res || res.status !== 'ok') {
                throw new Error(res?.message || 'Failed to add server.');
            }
            configData = nextConfig;
        } catch (e) {
            addToast(`Error adding server: ${e.message || e.toString()}`, 'error');
        } finally {
            adding = { ...adding, [server.id]: false };
        }
    }

    async function loadData() {
        loading = true;
        error = '';
        try {
            const [catalogResp, configResp] = await Promise.all([getCatalog(), getConfig()]);
            if (catalogResp?.status === 'unauthorized' || configResp?.status === 'unauthorized') {
                return;
            }
            if (!catalogResp || catalogResp.status !== 'ok') {
                throw new Error(catalogResp?.message || 'Failed to load catalog.');
            }
            if (!configResp || configResp.status !== 'ok') {
                throw new Error(configResp?.message || 'Failed to load configuration.');
            }
            catalogServers = catalogResp.catalog?.servers || [];
            configData = configResp.config;
            buildSearchIndex(catalogServers);
            initSelections(catalogServers);
        } catch (e) {
            error = e.message || e.toString();
        } finally {
            loading = false;
        }
    }

    $: tagOptions = Array.from(new Set(catalogServers.flatMap((server) => server.tags || []))).sort();
    $: categoryOptions = Array.from(new Set(
        catalogServers.map((server) => server.category).filter(Boolean)
    )).sort();
    $: normalizedQuery = query.trim().toLowerCase();

    $: filteredServers = catalogServers.filter((server) => {
        if (!server?.id) {
            return false;
        }
        if (normalizedQuery) {
            const haystack = searchIndex[server.id] || '';
            if (!haystack.includes(normalizedQuery)) {
                return false;
            }
        }
        if (selectedCategory !== 'all' && server.category !== selectedCategory) {
            return false;
        }
        if (selectedTags.length > 0) {
            const serverTags = server.tags || [];
            const matches = selectedTags.some((tag) => serverTags.includes(tag));
            if (!matches) {
                return false;
            }
        }
        return true;
    });

    $: totalPages = Math.max(1, Math.ceil(filteredServers.length / PAGE_SIZE));
    $: if (page > totalPages) page = totalPages;
    $: pageStart = (page - 1) * PAGE_SIZE;
    $: pageEnd = Math.min(pageStart + PAGE_SIZE, filteredServers.length);
    $: visibleServers = filteredServers.slice(pageStart, pageStart + PAGE_SIZE);

    onMount(loadData);
</script>

<svelte:head>
    <title>Catalog | MCP Director</title>
</svelte:head>

<div class="space-y-8">
    <header>
        <h1 class="text-3xl font-extrabold text-gray-900 tracking-tight">Catalog</h1>
        <p class="mt-2 text-sm text-gray-600">Browse MCP servers and add them to your configuration.</p>
    </header>

    {#if error}
        <div class="bg-red-50 border-l-4 border-red-400 p-4 rounded-md animate-in fade-in slide-in-from-top-1">
            <div class="flex">
                <AlertCircle class="text-red-400 h-5 w-5" />
                <div class="ml-3">
                    <p class="text-sm text-red-700 font-medium">{error}</p>
                </div>
            </div>
        </div>
    {/if}

    <section class="bg-white shadow-sm rounded-xl border border-gray-200 p-5 space-y-4">
        <div class="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
            <label class="flex items-center gap-2 text-sm font-semibold text-gray-700 w-full sm:max-w-md">
                <div class="relative w-full">
                    <Search size={16} class="absolute left-3 top-1/2 -translate-y-1/2 text-gray-400" />
                    <input
                        type="search"
                        placeholder="Search catalog"
                        value={query}
                        on:input={handleSearchInput}
                        class="w-full rounded-lg border border-gray-300 pl-9 pr-3 py-2 text-sm shadow-sm focus:border-indigo-500 focus:ring-indigo-500"
                    />
                </div>
            </label>
            <label class="flex items-center gap-2 text-sm text-gray-600">
                <Filter size={16} class="text-indigo-500" />
                Category
                <select
                    value={selectedCategory}
                    on:change={(event) => setCategoryFilter(event.target.value)}
                    class="rounded-lg border border-gray-300 px-3 py-2 text-sm shadow-sm"
                >
                    <option value="all">All</option>
                    {#each categoryOptions as category}
                        <option value={category}>{category}</option>
                    {/each}
                </select>
            </label>
        </div>
        <div class="flex flex-wrap items-center gap-2">
            <span class="text-sm text-gray-600 flex items-center gap-1">
                <Tag size={14} class="text-indigo-500" />
                Tags
            </span>
            {#if tagOptions.length === 0}
                <span class="text-sm text-gray-400">No tags available.</span>
            {:else}
                {#each tagOptions as tag}
                    <button
                        type="button"
                        on:click={() => toggleTag(tag)}
                        class={`px-3 py-1 rounded-full text-xs font-semibold border transition-colors ${
                            selectedTags.includes(tag)
                                ? 'bg-indigo-600 border-indigo-600 text-white'
                                : 'bg-white border-gray-200 text-gray-600 hover:border-indigo-300 hover:text-indigo-600'
                        }`}
                    >
                        {tag}
                    </button>
                {/each}
            {/if}
        </div>
    </section>

    {#if loading}
        <div class="flex items-center justify-center py-12">
            <Loader2 class="animate-spin text-indigo-600 mr-2" size={24} />
            <span class="text-gray-600 font-medium">Loading catalog...</span>
        </div>
    {:else if filteredServers.length === 0}
        <div class="text-center py-12 bg-white rounded-xl border border-dashed border-gray-300">
            <Server size={40} class="mx-auto text-gray-400 mb-3" />
            <h3 class="text-lg font-medium text-gray-900">No matching servers</h3>
            <p class="text-gray-500 mt-2">Try adjusting the search or filters.</p>
        </div>
    {:else}
        <div class="space-y-4">
            {#each visibleServers as server}
                {@const selected = getSelectedConnection(server)}
                {@const connectionId = `connection-${server.id}`}
                <article class="bg-white shadow-sm rounded-xl border border-gray-200 p-6 space-y-4">
                    <div class="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
                        <div>
                            <div class="flex items-center gap-3">
                                <h3 class="text-lg font-semibold text-gray-900">{server.name}</h3>
                                {#if server.status}
                                    <span class="px-2 py-0.5 rounded-full text-xs font-semibold bg-gray-100 text-gray-600">
                                        {server.status}
                                    </span>
                                {/if}
                            </div>
                            <p class="mt-1 text-sm text-gray-600">{server.description}</p>
                            <div class="mt-3 flex flex-wrap gap-2">
                                {#each server.tags || [] as tag}
                                    <span class="px-2 py-0.5 rounded-full text-xs font-semibold bg-indigo-50 text-indigo-700">
                                        {tag}
                                    </span>
                                {/each}
                            </div>
                        </div>
                        <div class="text-sm text-gray-500 flex items-center gap-2">
                            <span class="px-2 py-0.5 rounded-full bg-gray-100 text-gray-600 font-semibold">{server.category}</span>
                        </div>
                    </div>

                    <div class="grid grid-cols-1 gap-4 sm:grid-cols-3 sm:items-end">
                        <div class="sm:col-span-2">
                            <label class="block text-sm font-medium text-gray-700 mb-1" for={connectionId}>Connection</label>
                            <select
                                id={connectionId}
                                value={connectionSelection[server.id] || server.connections?.[0]?.id}
                                on:change={(event) => setConnectionSelection(server.id, event.target.value)}
                                class="w-full rounded-lg border border-gray-300 px-3 py-2 text-sm shadow-sm"
                            >
                                {#each server.connections || [] as connection}
                                    <option value={connection.id}>{connection.displayName || connection.id}</option>
                                {/each}
                            </select>
                        </div>
                        <div class="flex justify-end">
                            <button
                                type="button"
                                on:click={() => handleAdd(server)}
                                disabled={adding[server.id] || isConfigured(server.id)}
                                class="inline-flex items-center justify-center gap-2 rounded-lg bg-indigo-600 px-4 py-2 text-sm font-semibold text-white shadow-sm hover:bg-indigo-700 disabled:opacity-60 disabled:cursor-not-allowed"
                            >
                                <Plus size={16} />
                                {isConfigured(server.id) ? 'Added' : 'Add server'}
                            </button>
                        </div>
                    </div>

                    {#if selected}
                        <div class="bg-gray-50 rounded-lg border border-gray-200 p-4 space-y-2 text-sm text-gray-700">
                            <div class="flex items-center gap-2 font-semibold text-gray-700">
                                <span class="px-2 py-0.5 rounded-full bg-white border border-gray-200 text-gray-600">
                                    {selected.transport}
                                </span>
                                <span>{selected.displayName || selected.id}</span>
                            </div>
                            {#if selected.transport === 'subprocess'}
                                <div>
                                    <span class="font-semibold text-gray-600">Command:</span>
                                    <span class="ml-2 font-mono">{selected.command}</span>
                                </div>
                                <div>
                                    <span class="font-semibold text-gray-600">Args:</span>
                                    <span class="ml-2 font-mono">{(selected.args || []).join(' ')}</span>
                                </div>
                            {:else}
                                <div>
                                    <span class="font-semibold text-gray-600">URL:</span>
                                    <span class="ml-2 font-mono break-all">{selected.url}</span>
                                </div>
                            {/if}
                            {#if hasExtras(selected)}
                                <div class="text-xs text-amber-700">
                                    Note: headers/query are not applied to MCP Director config yet.
                                </div>
                            {/if}
                        </div>

                        {#if selected.params?.length}
                            <div class="grid grid-cols-1 gap-4 sm:grid-cols-2">
                                {#each selected.params as param}
                                    {@const paramFieldId = `param-${server.id}-${selected.id}-${param.id}`}
                                    <div class="space-y-1">
                                        <label class="block text-sm font-medium text-gray-700" for={paramFieldId}>
                                            {param.label}
                                            {#if param.required !== false}
                                                <span class="text-red-500">*</span>
                                            {/if}
                                        </label>
                                        {#if param.enum?.length}
                                            <select
                                                id={paramFieldId}
                                                value={getParamValue(server.id, selected.id, param)}
                                                on:change={(event) => setParamValue(server.id, selected.id, param.id, event.target.value)}
                                                class="w-full rounded-lg border border-gray-300 px-3 py-2 text-sm shadow-sm"
                                            >
                                                <option value="">Select...</option>
                                                {#each param.enum as option}
                                                    <option value={String(option)}>{String(option)}</option>
                                                {/each}
                                            </select>
                                        {:else if param.type === 'boolean'}
                                            <select
                                                id={paramFieldId}
                                                value={getParamValue(server.id, selected.id, param)}
                                                on:change={(event) => setParamValue(server.id, selected.id, param.id, event.target.value)}
                                                class="w-full rounded-lg border border-gray-300 px-3 py-2 text-sm shadow-sm"
                                            >
                                                <option value="">Select...</option>
                                                <option value="true">true</option>
                                                <option value="false">false</option>
                                            </select>
                                        {:else}
                                            <input
                                                id={paramFieldId}
                                                type={param.sensitive ? 'password' : (param.type === 'number' || param.type === 'integer' ? 'number' : 'text')}
                                                value={getParamValue(server.id, selected.id, param)}
                                                on:input={(event) => setParamValue(server.id, selected.id, param.id, event.target.value)}
                                                placeholder={param.example ? String(param.example) : ''}
                                                class="w-full rounded-lg border border-gray-300 px-3 py-2 text-sm shadow-sm"
                                            />
                                        {/if}
                                        {#if param.description}
                                            <p class="text-xs text-gray-500">{param.description}</p>
                                        {/if}
                                    </div>
                                {/each}
                            </div>
                        {/if}
                    {/if}
                </article>
            {/each}
        </div>

        <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
            <div class="text-sm text-gray-600">
                Showing {filteredServers.length === 0 ? 0 : pageStart + 1}-{pageEnd} of {filteredServers.length}
            </div>
            <div class="flex items-center gap-2">
                <button
                    type="button"
                    on:click={() => (page = Math.max(1, page - 1))}
                    disabled={page === 1}
                    class="rounded-lg border border-gray-300 px-3 py-1.5 text-sm font-semibold text-gray-600 hover:bg-gray-50 disabled:opacity-50"
                >
                    Prev
                </button>
                {#each Array.from({ length: totalPages }, (_, index) => index + 1) as pageNumber}
                    <button
                        type="button"
                        on:click={() => (page = pageNumber)}
                        class={`rounded-lg border px-3 py-1.5 text-sm font-semibold ${
                            pageNumber === page
                                ? 'border-indigo-600 bg-indigo-600 text-white'
                                : 'border-gray-300 text-gray-600 hover:bg-gray-50'
                        }`}
                    >
                        {pageNumber}
                    </button>
                {/each}
                <button
                    type="button"
                    on:click={() => (page = Math.min(totalPages, page + 1))}
                    disabled={page === totalPages}
                    class="rounded-lg border border-gray-300 px-3 py-1.5 text-sm font-semibold text-gray-600 hover:bg-gray-50 disabled:opacity-50"
                >
                    Next
                </button>
            </div>
        </div>
    {/if}
</div>
