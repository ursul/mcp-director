<script lang="ts">
    import { onMount, onDestroy } from 'svelte';
    import { getClients } from '$lib/api';
    import { Users, AlertCircle, Loader2, Link2, Clock } from 'lucide-svelte';

    let clients = [];
    let filteredClients = [];
    let loading = true;
    let refreshing = false;
    let error = '';
    let profileFilter = 'all';
    let projectFilter = 'all';
    let refreshTimer: ReturnType<typeof setInterval> | undefined;
    let refreshIntervalMs = 10000;
    const refreshOptions = [5000, 10000, 30000, 60000];
    const FILTER_ALL = 'all';
    const FILTER_ANONYMOUS = 'anonymous';
    const FILTER_NO_PROJECT = 'no-project';

    $: profileOptions = Array.from(new Set(clients.map((client) => client.profile).filter(Boolean))).sort();
    $: projectOptions = Array.from(new Set(clients.map((client) => client.project).filter(Boolean))).sort();
    $: hasAnonymous = clients.some((client) => !client.profile);
    $: hasNoProject = clients.some((client) => !client.project);
    $: filteredClients = clients.filter((client) => {
        const profileValue = client.profile ? client.profile : FILTER_ANONYMOUS;
        const projectValue = client.project ? client.project : FILTER_NO_PROJECT;
        const profileMatches = profileFilter === FILTER_ALL || profileFilter === profileValue;
        const projectMatches = projectFilter === FILTER_ALL || projectFilter === projectValue;
        return profileMatches && projectMatches;
    });
    $: if (!hasAnonymous && profileFilter === FILTER_ANONYMOUS) {
        profileFilter = FILTER_ALL;
    }
    $: if (!hasNoProject && projectFilter === FILTER_NO_PROJECT) {
        projectFilter = FILTER_ALL;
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

    function formatLastRequest(ms) {
        if (!ms) {
            return 'No requests yet';
        }
        return new Date(ms).toLocaleString();
    }

    function handleIntervalChange(event: Event) {
        const target = event.currentTarget as HTMLSelectElement;
        refreshIntervalMs = Number(target.value);
        resetRefreshTimer();
    }

    async function loadData({ silent = false } = {}) {
        if (silent) {
            if (refreshing || loading) {
                return;
            }
            refreshing = true;
        } else {
            loading = true;
        }
        error = '';
        try {
            const resp = await getClients();
            if (resp?.status === 'unauthorized') {
                return;
            }
            if (!resp || resp.status !== 'ok') {
                throw new Error(resp?.message || 'Failed to load clients');
            }
            clients = resp.clients || [];
        } catch (e) {
            error = e.message || e.toString();
        } finally {
            if (silent) {
                refreshing = false;
            } else {
                loading = false;
            }
        }
    }

    function resetRefreshTimer() {
        if (refreshTimer) {
            clearInterval(refreshTimer);
        }
        refreshTimer = setInterval(() => {
            loadData({ silent: true });
        }, refreshIntervalMs);
    }

    onMount(() => {
        loadData();
        resetRefreshTimer();
    });

    onDestroy(() => {
        if (refreshTimer) {
            clearInterval(refreshTimer);
        }
    });
</script>

<svelte:head>
    <title>Clients | MCP Director</title>
</svelte:head>

<div class="space-y-8">
    <header>
        <h1 class="text-3xl font-extrabold text-gray-900 tracking-tight">Clients</h1>
        <p class="mt-2 text-sm text-gray-600">
            See active client connections and their last activity. Auto-refreshes every {Math.round(refreshIntervalMs / 1000)} seconds.
        </p>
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

    <div class="bg-white shadow-sm rounded-xl border border-gray-200 p-4 flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
        <div class="text-sm font-semibold text-gray-700">Filter clients</div>
        <div class="flex flex-col gap-3 sm:flex-row sm:items-center">
            <label class="text-sm text-gray-600 flex flex-col sm:flex-row sm:items-center gap-2">
                Refresh
                <select
                    class="rounded-lg border-gray-300 px-3 py-2 text-sm shadow-sm"
                    value={refreshIntervalMs}
                    on:change={handleIntervalChange}
                >
                    {#each refreshOptions as interval}
                        <option value={interval}>{Math.round(interval / 1000)}s</option>
                    {/each}
                </select>
            </label>
            <label class="text-sm text-gray-600 flex flex-col sm:flex-row sm:items-center gap-2">
                Profile
                <select bind:value={profileFilter} class="rounded-lg border-gray-300 px-3 py-2 text-sm shadow-sm">
                    <option value={FILTER_ALL}>All profiles</option>
                    {#if hasAnonymous}
                        <option value={FILTER_ANONYMOUS}>Anonymous</option>
                    {/if}
                    {#each profileOptions as profile}
                        <option value={profile}>{profile}</option>
                    {/each}
                </select>
            </label>
            <label class="text-sm text-gray-600 flex flex-col sm:flex-row sm:items-center gap-2">
                Project
                <select bind:value={projectFilter} class="rounded-lg border-gray-300 px-3 py-2 text-sm shadow-sm">
                    <option value={FILTER_ALL}>All projects</option>
                    {#if hasNoProject}
                        <option value={FILTER_NO_PROJECT}>No project (all servers)</option>
                    {/if}
                    {#each projectOptions as project}
                        <option value={project}>{project}</option>
                    {/each}
                </select>
            </label>
        </div>
    </div>

    {#if loading}
        <div class="flex items-center justify-center py-12">
            <Loader2 class="animate-spin text-indigo-600 mr-2" size={24} />
            <span class="text-gray-600 font-medium">Loading clients...</span>
        </div>
    {:else}
        {#if clients.length === 0}
            <div class="text-center py-20 bg-white rounded-xl border border-dashed border-gray-300">
                <Users size={48} class="mx-auto text-gray-400 mb-4" />
                <h3 class="text-lg font-medium text-gray-900">No active clients</h3>
                <p class="text-gray-500 mt-2">Clients will appear after they connect to the HTTP or SSE endpoints.</p>
            </div>
        {:else if filteredClients.length === 0}
            <div class="text-center py-20 bg-white rounded-xl border border-dashed border-gray-300">
                <Users size={48} class="mx-auto text-gray-400 mb-4" />
                <h3 class="text-lg font-medium text-gray-900">No matching clients</h3>
                <p class="text-gray-500 mt-2">Try adjusting the profile or project filters.</p>
            </div>
        {:else}
            <div class="bg-white shadow-sm rounded-xl border border-gray-200 overflow-hidden">
                <table class="min-w-full divide-y divide-gray-200">
                    <thead class="bg-gray-50">
                        <tr>
                            <th scope="col" class="px-6 py-3 text-left text-xs font-semibold text-gray-500 uppercase tracking-wider">Client</th>
                            <th scope="col" class="px-6 py-3 text-left text-xs font-semibold text-gray-500 uppercase tracking-wider">Endpoint</th>
                            <th scope="col" class="px-6 py-3 text-left text-xs font-semibold text-gray-500 uppercase tracking-wider">Project</th>
                            <th scope="col" class="px-6 py-3 text-left text-xs font-semibold text-gray-500 uppercase tracking-wider">Last Request</th>
                        </tr>
                    </thead>
                    <tbody class="bg-white divide-y divide-gray-200">
                        {#each filteredClients as client}
                            <tr class="hover:bg-gray-50 transition-colors">
                                <td class="px-6 py-4 whitespace-nowrap">
                                    <div class="flex items-center">
                                        <div class="flex-shrink-0 h-8 w-8 bg-indigo-100 rounded-lg flex items-center justify-center text-indigo-600">
                                            <Users size={16} />
                                        </div>
                                        <div class="ml-4">
                                            <div class="text-sm font-bold text-gray-900">
                                                {client.profile || 'Anonymous connection'}
                                            </div>
                                            <div class="text-xs text-gray-500">ID: {client.id}</div>
                                        </div>
                                    </div>
                                </td>
                                <td class="px-6 py-4 text-sm text-gray-600">
                                    <div class="flex items-center text-gray-800 font-medium">
                                        <Link2 size={14} class="mr-2 text-indigo-500" />
                                        {formatEndpoint(client)}
                                    </div>
                                    {#if client.params && Object.keys(client.params).length > 0}
                                        <div class="text-xs text-gray-500 mt-1">
                                            Params: {formatParams(client.params)}
                                        </div>
                                    {/if}
                                </td>
                                <td class="px-6 py-4 text-sm text-gray-600">
                                    {client.project || 'No project (all servers)'}
                                </td>
                                <td class="px-6 py-4 text-sm text-gray-600">
                                    <div class="flex items-center">
                                        <Clock size={14} class="mr-2 text-gray-400" />
                                        {formatLastRequest(client.last_request_ms)}
                                    </div>
                                </td>
                            </tr>
                        {/each}
                    </tbody>
                </table>
            </div>
        {/if}
    {/if}
</div>
