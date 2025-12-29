<script lang="ts">
    import { onMount } from 'svelte';
    import { getConfig, getTools, updateConfig } from '$lib/api';
    import { Wrench, Box, Loader2, AlertCircle, Search, Filter, Ban, CheckCircle2 } from 'lucide-svelte';

    let tools = [];
    let loading = true;
    let error = '';
    let query = '';
    let serverFilter = 'all';
    let statusFilter = 'all';
    let page = 1;
    let configData = null;
    let saving = false;

    const PAGE_SIZE = 50;

    async function loadData() {
        loading = true;
        try {
            const [toolsResp, configResp] = await Promise.all([
                getTools({ includeDisabled: true }),
                getConfig()
            ]);
            if (toolsResp?.status === 'unauthorized' || configResp?.status === 'unauthorized') {
                return;
            }
            if (!toolsResp || toolsResp.status === 'error') {
                throw new Error(toolsResp?.message || 'Failed to load tools');
            }
            if (!configResp || configResp.status !== 'ok') {
                throw new Error(configResp?.message || 'Failed to load configuration');
            }
            tools = toolsResp.tools || [];
            configData = configResp.config;
        } catch (e) {
            error = e.toString();
        } finally {
            loading = false;
        }
    }

    function handleSearchInput(event) {
        query = event.target.value;
        page = 1;
    }

    function handleServerFilter(event) {
        serverFilter = event.target.value;
        page = 1;
    }

    function handleStatusFilter(event) {
        statusFilter = event.target.value;
        page = 1;
    }

    async function toggleToolDisabled(tool) {
        if (!configData || saving) {
            return;
        }
        saving = true;
        error = '';
        try {
            const current = configData.settings?.disabled_tools || [];
            const disabledSet = new Set(current);
            if (tool.disabled) {
                disabledSet.delete(tool.name);
            } else {
                disabledSet.add(tool.name);
            }
            const nextConfig = {
                ...configData,
                settings: {
                    ...configData.settings,
                    disabled_tools: Array.from(disabledSet)
                }
            };
            const resp = await updateConfig(nextConfig);
            if (resp?.status === 'unauthorized') {
                return;
            }
            if (!resp || resp.status !== 'ok') {
                throw new Error(resp?.message || 'Failed to update tool status');
            }
            configData = nextConfig;
            tools = tools.map((item) => {
                if (item.name === tool.name) {
                    return { ...item, disabled: !tool.disabled };
                }
                return item;
            });
        } catch (e) {
            error = e.message || e.toString();
        } finally {
            saving = false;
        }
    }

    $: normalizedQuery = query.trim().toLowerCase();
    $: serverOptions = Array.from(new Set(tools.map((tool) => tool.server_name).filter(Boolean))).sort();
    $: if (serverFilter !== 'all' && !serverOptions.includes(serverFilter)) {
        serverFilter = 'all';
    }
    $: filteredTools = tools.filter((tool) => {
        if (serverFilter !== 'all' && tool.server_name !== serverFilter) {
            return false;
        }
        if (statusFilter === 'disabled' && !tool.disabled) {
            return false;
        }
        if (statusFilter === 'enabled' && tool.disabled) {
            return false;
        }
        if (!normalizedQuery) {
            return true;
        }
        const haystack = `${tool.name || ''} ${tool.description || ''} ${tool.server_name || ''}`.toLowerCase();
        return haystack.includes(normalizedQuery);
    });
    $: totalPages = Math.max(1, Math.ceil(filteredTools.length / PAGE_SIZE));
    $: if (page > totalPages) page = totalPages;
    $: pageStart = (page - 1) * PAGE_SIZE;
    $: pageEnd = Math.min(pageStart + PAGE_SIZE, filteredTools.length);
    $: visibleTools = filteredTools.slice(pageStart, pageStart + PAGE_SIZE);

    onMount(loadData);
</script>

<svelte:head>
    <title>Tools | MCP Director</title>
</svelte:head>

<div class="space-y-8">
    <header>
        <h1 class="text-3xl font-extrabold text-gray-900 tracking-tight">Tools</h1>
        <p class="mt-2 text-sm text-gray-600">Browse and explore available tools from your MCP servers.</p>
    </header>

    {#if loading}
        <div class="flex items-center justify-center py-20">
            <Loader2 class="animate-spin text-indigo-600 mr-2" size={32} />
            <span class="text-lg font-medium text-gray-600">Discovering tools...</span>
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
        {#if tools.length === 0}
            <div class="text-center py-20 bg-white rounded-xl border border-dashed border-gray-300">
                <Wrench size={48} class="mx-auto text-gray-400 mb-4" />
                <h3 class="text-lg font-medium text-gray-900">No tools found</h3>
                <p class="text-gray-500 mt-2">Make sure you have active servers with registered tools.</p>
            </div>
        {:else}
            <div class="bg-white shadow-sm rounded-xl border border-gray-200 p-4 flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
                <label class="flex items-center gap-2 text-sm font-semibold text-gray-700 w-full sm:max-w-md">
                    <div class="relative w-full">
                        <Search size={16} class="absolute left-3 top-1/2 -translate-y-1/2 text-gray-400" />
                        <input
                            type="search"
                            placeholder="Search tools"
                            value={query}
                            on:input={handleSearchInput}
                            class="w-full rounded-lg border border-gray-300 pl-9 pr-3 py-2 text-sm shadow-sm focus:border-indigo-500 focus:ring-indigo-500"
                        />
                    </div>
                </label>
                <div class="flex flex-col gap-3 sm:flex-row sm:items-center">
                    <label class="flex items-center gap-2 text-sm text-gray-600">
                        <Filter size={16} class="text-indigo-500" />
                        Server
                        <select value={serverFilter} on:change={handleServerFilter} class="rounded-lg border border-gray-300 px-3 py-2 text-sm shadow-sm">
                            <option value="all">All servers</option>
                            {#each serverOptions as server}
                                <option value={server}>{server}</option>
                            {/each}
                        </select>
                    </label>
                    <label class="flex items-center gap-2 text-sm text-gray-600">
                        Status
                        <select value={statusFilter} on:change={handleStatusFilter} class="rounded-lg border border-gray-300 px-3 py-2 text-sm shadow-sm">
                            <option value="all">All</option>
                            <option value="enabled">Enabled</option>
                            <option value="disabled">Disabled</option>
                        </select>
                    </label>
                </div>
            </div>

            {#if filteredTools.length === 0}
                <div class="text-center py-16 bg-white rounded-xl border border-dashed border-gray-300">
                    <Wrench size={40} class="mx-auto text-gray-400 mb-3" />
                    <h3 class="text-lg font-medium text-gray-900">No matching tools</h3>
                    <p class="text-gray-500 mt-2">Try adjusting the search or server filter.</p>
                </div>
            {:else}
                <div class="bg-white shadow-sm rounded-xl border border-gray-200 overflow-hidden">
                    <table class="min-w-full divide-y divide-gray-200">
                        <thead class="bg-gray-50">
                            <tr>
                                <th scope="col" class="px-4 py-3 text-left text-xs font-semibold text-gray-500 uppercase tracking-wider">Tool</th>
                                <th scope="col" class="px-4 py-3 text-left text-xs font-semibold text-gray-500 uppercase tracking-wider">Server</th>
                                <th scope="col" class="px-4 py-3 text-left text-xs font-semibold text-gray-500 uppercase tracking-wider">Status</th>
                                <th scope="col" class="px-4 py-3 text-left text-xs font-semibold text-gray-500 uppercase tracking-wider">Description</th>
                                <th scope="col" class="px-4 py-3 text-right text-xs font-semibold text-gray-500 uppercase tracking-wider">Action</th>
                            </tr>
                        </thead>
                        <tbody class="bg-white divide-y divide-gray-200">
                            {#each visibleTools as tool}
                                <tr class="hover:bg-gray-50 transition-colors">
                                    <td class="px-4 py-3 text-sm font-semibold text-gray-900">
                                        <div class="flex items-center gap-2">
                                            <Wrench size={14} class="text-indigo-500" />
                                            {tool.name}
                                        </div>
                                    </td>
                                    <td class="px-4 py-3 text-sm text-gray-600">
                                        <span class="inline-flex items-center px-2 py-0.5 rounded text-xs font-medium bg-gray-100 text-gray-600 border border-gray-200">
                                            <Box size={12} class="mr-1" />
                                            {tool.server_name}
                                        </span>
                                    </td>
                                    <td class="px-4 py-3 text-sm">
                                        {#if tool.disabled}
                                            <span class="inline-flex items-center gap-1 rounded-full bg-gray-100 px-2 py-0.5 text-xs font-semibold text-gray-600">
                                                <Ban size={12} />
                                                Disabled
                                            </span>
                                        {:else}
                                            <span class="inline-flex items-center gap-1 rounded-full bg-emerald-100 px-2 py-0.5 text-xs font-semibold text-emerald-700">
                                                <CheckCircle2 size={12} />
                                                Enabled
                                            </span>
                                        {/if}
                                    </td>
                                    <td class="px-4 py-3 text-sm text-gray-500">
                                        {tool.description || 'No description provided.'}
                                    </td>
                                    <td class="px-4 py-3 text-right text-sm">
                                        <button
                                            type="button"
                                            on:click={() => toggleToolDisabled(tool)}
                                            class={`inline-flex items-center gap-1 rounded-lg px-3 py-1.5 text-xs font-semibold border ${
                                                tool.disabled
                                                    ? 'border-emerald-200 bg-emerald-50 text-emerald-700 hover:bg-emerald-100'
                                                    : 'border-red-200 bg-red-50 text-red-700 hover:bg-red-100'
                                            }`}
                                            disabled={saving}
                                        >
                                            {tool.disabled ? 'Enable' : 'Disable'}
                                        </button>
                                    </td>
                                </tr>
                            {/each}
                        </tbody>
                    </table>
                </div>
                <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between mt-4">
                    <div class="text-sm text-gray-600">
                        Showing {filteredTools.length === 0 ? 0 : pageStart + 1}-{pageEnd} of {filteredTools.length}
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
        {/if}
    {/if}
</div>
