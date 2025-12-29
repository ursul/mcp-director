<script lang="ts">
    import { onMount } from 'svelte';
    import { getConfig, updateConfig } from '$lib/api';
    import { Briefcase, Plus, Trash2, Server, AlertCircle, Loader2, Pencil } from 'lucide-svelte';

    let projects = [];
    let availableServers = [];
    let configData = null;
    let newProjectName = '';
    let selectedServers = [];
    let newOverrides = {};
    let editingName = '';
    let editServers = [];
    let editOverrides = {};
    let prevSelectedServers = [];
    let prevEditServers = [];
    let error = '';
    let loading = true;

    function parseArgs(value) {
        return value.split(' ').map((item) => item.trim()).filter((item) => item);
    }

    function parseEnv(text) {
        const env = {};
        text.split('\n').forEach((line) => {
            const trimmed = line.trim();
            if (!trimmed || !trimmed.includes('=')) {
                return;
            }
            const [key, ...rest] = trimmed.split('=');
            if (!key) {
                return;
            }
            env[key.trim()] = rest.join('=').trim();
        });
        return env;
    }

    function formatEnv(env) {
        if (!env) {
            return '';
        }
        return Object.entries(env)
            .map(([key, value]) => `${key}=${value ?? ''}`)
            .join('\n');
    }

    function toId(value) {
        return value.replace(/[^a-zA-Z0-9_-]/g, '-');
    }

    function buildOverrides(servers, overrides) {
        const result = {};
        servers.forEach((name) => {
            const form = overrides[name];
            if (!form) {
                return;
            }
            const env = parseEnv(form.env || '');
            const args = parseArgs(form.args || '');
            if (Object.keys(env).length === 0 && args.length === 0) {
                return;
            }
            result[name] = {};
            if (Object.keys(env).length > 0) {
                result[name].env = env;
            }
            if (args.length > 0) {
                result[name].args = args;
            }
        });
        return result;
    }

    function syncOverrides(servers, overrides, prevServers, setOverrides, setPrevServers) {
        const added = servers.filter((server) => !prevServers.includes(server));
        const removed = prevServers.filter((server) => !servers.includes(server));
        if (added.length === 0 && removed.length === 0) {
            return;
        }
        const nextOverrides = { ...overrides };
        added.forEach((server) => {
            if (!nextOverrides[server]) {
                nextOverrides[server] = { env: '', args: '' };
            }
        });
        removed.forEach((server) => {
            delete nextOverrides[server];
        });
        setOverrides(nextOverrides);
        setPrevServers([...servers]);
    }

    $: syncOverrides(
        selectedServers,
        newOverrides,
        prevSelectedServers,
        (value) => (newOverrides = value),
        (value) => (prevSelectedServers = value)
    );

    $: syncOverrides(
        editServers,
        editOverrides,
        prevEditServers,
        (value) => (editOverrides = value),
        (value) => (prevEditServers = value)
    );

    async function loadData() {
        loading = true;
        error = '';
        try {
            const configResp = await getConfig();
            if (configResp?.status === 'unauthorized') {
                return;
            }
            if (!configResp || configResp.status !== 'ok') {
                throw new Error(configResp?.message || 'Failed to load configuration');
            }
            configData = configResp.config;
            projects = Object.entries(configData.projects || {}).map(([name, config]) => ({
                name,
                config
            }));
            availableServers = Object.keys(configData.servers || {});
        } catch (e) {
            error = e.message || e.toString();
        } finally {
            loading = false;
        }
    }

    async function handleAddProject() {
        if (!configData) {
            error = 'Configuration is not loaded yet.';
            return;
        }
        if (!newProjectName) {
            error = 'Project name is required';
            return;
        }
        if (configData.projects && configData.projects[newProjectName]) {
            error = `Project "${newProjectName}" already exists.`;
            return;
        }

        const nextConfig = {
            ...configData,
            projects: {
                ...(configData.projects || {}),
                [newProjectName]: {
                    servers: selectedServers,
                    overrides: buildOverrides(selectedServers, newOverrides)
                }
            }
        };

        try {
            const res = await updateConfig(nextConfig);
            if (res?.status === 'unauthorized') {
                return;
            }
            if (res.status !== 'ok') {
                throw new Error(res.message || 'Failed to save project');
            }
            newProjectName = '';
            selectedServers = [];
            newOverrides = {};
            prevSelectedServers = [];
            error = '';
            await loadData();
        } catch (e) {
            error = e.message || e.toString();
        }
    }

    async function handleRemoveProject(name) {
        if (!configData) {
            error = 'Configuration is not loaded yet.';
            return;
        }
        if (confirm(`Are you sure you want to remove project ${name}?`)) {
            try {
                const { [name]: _removed, ...rest } = configData.projects || {};
                const nextConfig = {
                    ...configData,
                    projects: rest,
                    settings: {
                        ...configData.settings,
                        default_project: configData.settings?.default_project === name ? null : configData.settings?.default_project
                    }
                };
                const res = await updateConfig(nextConfig);
                if (res?.status === 'unauthorized') {
                    return;
                }
                if (res.status !== 'ok') {
                    throw new Error(res.message || 'Failed to remove project');
                }
                if (editingName === name) {
                    cancelEdit();
                }
                await loadData();
            } catch (e) {
                error = e.message || e.toString();
            }
        }
    }

    function startEdit(project) {
        editingName = project.name;
        editServers = [...(project.config?.servers || [])];
        editOverrides = {};
        editServers.forEach((server) => {
            const override = project.config?.overrides?.[server] || {};
            editOverrides[server] = {
                args: (override.args || []).join(' '),
                env: formatEnv(override.env)
            };
        });
        prevEditServers = [...editServers];
    }

    function cancelEdit() {
        editingName = '';
        editServers = [];
        editOverrides = {};
        prevEditServers = [];
    }

    async function handleUpdateProject() {
        if (!configData || !editingName) {
            return;
        }

        const nextConfig = {
            ...configData,
            projects: {
                ...(configData.projects || {}),
                [editingName]: {
                    servers: editServers,
                    overrides: buildOverrides(editServers, editOverrides)
                }
            }
        };

        try {
            const res = await updateConfig(nextConfig);
            if (res?.status === 'unauthorized') {
                return;
            }
            if (res.status !== 'ok') {
                throw new Error(res.message || 'Failed to save project');
            }
            cancelEdit();
            await loadData();
        } catch (e) {
            error = e.message || e.toString();
        }
    }

    onMount(loadData);
</script>

<svelte:head>
    <title>Projects | MCP Director</title>
</svelte:head>

<div class="space-y-10">
    <header>
        <h1 class="text-3xl font-extrabold text-gray-900 tracking-tight">Projects</h1>
        <p class="mt-2 text-sm text-gray-600">Switch between different isolated MCP environments.</p>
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

    {#if loading && projects.length === 0}
        <div class="flex items-center justify-center py-12">
            <Loader2 class="animate-spin text-indigo-600 mr-2" size={24} />
            <span class="text-gray-600 font-medium">Loading projects...</span>
        </div>
    {:else}
        <!-- Projects List -->
        <div class="bg-white shadow-sm rounded-xl border border-gray-200 overflow-hidden">
            <table class="min-w-full divide-y divide-gray-200">
                <thead class="bg-gray-50">
                    <tr>
                        <th scope="col" class="px-6 py-3 text-left text-xs font-semibold text-gray-500 uppercase tracking-wider">Project Name</th>
                        <th scope="col" class="px-6 py-3 text-left text-xs font-semibold text-gray-500 uppercase tracking-wider">Servers</th>
                        <th scope="col" class="px-6 py-3 text-right text-xs font-semibold text-gray-500 uppercase tracking-wider">Actions</th>
                    </tr>
                </thead>
                <tbody class="bg-white divide-y divide-gray-200">
                    {#each projects as project}
                        <tr class="hover:bg-gray-50 transition-colors">
                            <td class="px-6 py-4 whitespace-nowrap">
                                <div class="flex items-center">
                                    <div class="flex-shrink-0 h-8 w-8 bg-indigo-100 text-indigo-600 rounded-lg flex items-center justify-center">
                                        <Briefcase size={18} />
                                    </div>
                                    <div class="ml-4">
                                        <div class="flex items-center">
                                            <span class="text-sm font-bold text-gray-900">{project.name}</span>
                                        </div>
                                    </div>
                                </div>
                            </td>
                            <td class="px-6 py-4 text-sm text-gray-600">
                                {#if project.config?.servers?.length}
                                    {project.config.servers.join(', ')}
                                {:else}
                                    <span class="text-gray-400 italic">No servers</span>
                                {/if}
                            </td>
                            <td class="px-6 py-4 whitespace-nowrap text-right text-sm font-medium">
                                <div class="flex items-center justify-end gap-2">
                                    <button
                                        on:click={() => startEdit(project)}
                                        class="inline-flex items-center justify-center h-9 w-9 rounded-lg text-indigo-600 hover:text-indigo-900 hover:bg-indigo-50 transition-colors"
                                        title="Edit Project"
                                    >
                                        <Pencil size={18} />
                                    </button>
                                    <button
                                        on:click={() => handleRemoveProject(project.name)}
                                        class="inline-flex items-center justify-center h-9 w-9 rounded-lg text-red-600 hover:text-red-900 hover:bg-red-50 transition-colors"
                                        title="Remove Project"
                                    >
                                        <Trash2 size={18} />
                                    </button>
                                </div>
                            </td>
                        </tr>
                    {/each}
                    {#if projects.length === 0}
                        <tr>
                            <td colspan="3" class="px-6 py-10 text-center text-sm text-gray-500 italic">
                                No projects found.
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
                        <h2 class="text-lg font-semibold text-gray-900">Edit Project</h2>
                    </div>
                    <span class="text-sm font-medium text-gray-500">{editingName}</span>
                </div>
                <div class="p-6 space-y-6">
                    <div>
                        <label for="edit-project-name" class="block text-sm font-medium text-gray-700 mb-1">Project Name</label>
                        <input
                            id="edit-project-name"
                            value={editingName}
                            disabled
                            class="block w-full rounded-lg border-gray-200 bg-gray-50 shadow-sm sm:text-sm p-2.5 border text-gray-500"
                        />
                    </div>

                    <div>
                        <span class="block text-sm font-medium text-gray-700 mb-3 flex items-center">
                            <Server size={16} class="mr-2 text-indigo-500" /> Select Servers
                        </span>
                        <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3">
                            {#each availableServers as server}
                                <label class="relative flex items-center p-3 rounded-lg border border-gray-200 hover:bg-gray-50 cursor-pointer transition-colors">
                                    <input
                                        type="checkbox"
                                        bind:group={editServers}
                                        value={server}
                                        class="h-4 w-4 text-indigo-600 focus:ring-indigo-500 border-gray-300 rounded"
                                    />
                                    <span class="ml-3 text-sm font-medium text-gray-700">{server}</span>
                                </label>
                            {/each}
                            {#if availableServers.length === 0}
                                <p class="text-xs text-gray-500 italic py-2 col-span-full">No servers available. Add servers first.</p>
                            {/if}
                        </div>
                    </div>

                    {#if editServers.length}
                        <div class="space-y-4">
                            <div class="text-sm font-semibold text-gray-700">Overrides</div>
                            {#each editServers as server}
                                <div class="rounded-lg border border-gray-200 p-4 space-y-3">
                                    <div class="text-sm font-semibold text-gray-900">{server}</div>
                                    <div>
                                        <label for={`edit-args-${toId(server)}`} class="block text-sm font-medium text-gray-700 mb-1">Args override for {server}</label>
                                        <input
                                            id={`edit-args-${toId(server)}`}
                                            type="text"
                                            bind:value={editOverrides[server].args}
                                            placeholder="--flag value"
                                            class="block w-full rounded-lg border-gray-300 shadow-sm focus:ring-indigo-500 focus:border-indigo-500 sm:text-sm p-2.5 border"
                                        />
                                    </div>
                                    <div>
                                        <label for={`edit-env-${toId(server)}`} class="block text-sm font-medium text-gray-700 mb-1">Env override for {server}</label>
                                        <textarea
                                            id={`edit-env-${toId(server)}`}
                                            rows="3"
                                            bind:value={editOverrides[server].env}
                                            placeholder="KEY=value"
                                            class="block w-full rounded-lg border-gray-300 shadow-sm focus:ring-indigo-500 focus:border-indigo-500 sm:text-sm p-2.5 border"
                                        ></textarea>
                                        <p class="mt-1 text-xs text-gray-500">One KEY=value per line.</p>
                                    </div>
                                </div>
                            {/each}
                        </div>
                    {/if}

                    <div class="pt-2 flex flex-col sm:flex-row gap-3">
                        <button
                            on:click={handleUpdateProject}
                            class="w-full sm:w-auto inline-flex justify-center items-center py-2.5 px-6 border border-transparent shadow-sm text-sm font-bold rounded-lg text-white bg-indigo-600 hover:bg-indigo-700 focus:outline-none focus:ring-2 focus:ring-offset-2 focus:ring-indigo-500 transition-colors"
                        >
                            Save Changes
                        </button>
                        <button
                            on:click={cancelEdit}
                            class="w-full sm:w-auto inline-flex justify-center items-center py-2.5 px-6 border border-gray-300 shadow-sm text-sm font-semibold rounded-lg text-gray-700 bg-white hover:bg-gray-50 focus:outline-none focus:ring-2 focus:ring-offset-2 focus:ring-indigo-500 transition-colors"
                        >
                            Cancel
                        </button>
                    </div>
                </div>
            </section>
        {/if}

        <!-- Add Project Form -->
        <section class="bg-white shadow-sm rounded-xl border border-gray-200 overflow-hidden max-w-2xl">
            <div class="px-6 py-5 border-b border-gray-200 bg-gray-50 flex items-center">
                <Plus class="text-indigo-600 mr-3" size={20} />
                <h2 class="text-lg font-semibold text-gray-900">Add New Project</h2>
            </div>
            <div class="p-6 space-y-6">
                <div>
                    <label for="add-project-name" class="block text-sm font-medium text-gray-700 mb-1">Project Name</label>
                    <input
                        id="add-project-name"
                        type="text"
                        bind:value={newProjectName}
                        placeholder="e.g. My Next Venture"
                        class="block w-full rounded-lg border-gray-300 shadow-sm focus:ring-indigo-500 focus:border-indigo-500 sm:text-sm p-2.5 border"
                    />
                </div>

                <div>
                    <span class="block text-sm font-medium text-gray-700 mb-3 flex items-center">
                        <Server size={16} class="mr-2 text-indigo-500" /> Select Servers
                    </span>
                    <div class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-3">
                        {#each availableServers as server}
                            <label class="relative flex items-center p-3 rounded-lg border border-gray-200 hover:bg-gray-50 cursor-pointer transition-colors">
                                <input
                                    type="checkbox"
                                    bind:group={selectedServers}
                                    value={server}
                                    class="h-4 w-4 text-indigo-600 focus:ring-indigo-500 border-gray-300 rounded"
                                />
                                <span class="ml-3 text-sm font-medium text-gray-700">{server}</span>
                            </label>
                        {/each}
                        {#if availableServers.length === 0}
                            <p class="text-xs text-gray-500 italic py-2 col-span-full">No servers available. Add servers first.</p>
                        {/if}
                    </div>
                </div>

                {#if selectedServers.length}
                    <div class="space-y-4">
                        <div class="text-sm font-semibold text-gray-700">Overrides</div>
                        {#each selectedServers as server}
                            <div class="rounded-lg border border-gray-200 p-4 space-y-3">
                                <div class="text-sm font-semibold text-gray-900">{server}</div>
                                <div>
                                    <label for={`add-args-${toId(server)}`} class="block text-sm font-medium text-gray-700 mb-1">Args override for {server}</label>
                                    <input
                                        id={`add-args-${toId(server)}`}
                                        type="text"
                                        bind:value={newOverrides[server].args}
                                        placeholder="--flag value"
                                        class="block w-full rounded-lg border-gray-300 shadow-sm focus:ring-indigo-500 focus:border-indigo-500 sm:text-sm p-2.5 border"
                                    />
                                </div>
                                <div>
                                    <label for={`add-env-${toId(server)}`} class="block text-sm font-medium text-gray-700 mb-1">Env override for {server}</label>
                                    <textarea
                                        id={`add-env-${toId(server)}`}
                                        rows="3"
                                        bind:value={newOverrides[server].env}
                                        placeholder="KEY=value"
                                        class="block w-full rounded-lg border-gray-300 shadow-sm focus:ring-indigo-500 focus:border-indigo-500 sm:text-sm p-2.5 border"
                                    ></textarea>
                                    <p class="mt-1 text-xs text-gray-500">One KEY=value per line.</p>
                                </div>
                            </div>
                        {/each}
                    </div>
                {/if}

                <div class="pt-2">
                    <button
                        on:click={handleAddProject}
                        class="w-full sm:w-auto inline-flex justify-center items-center py-2.5 px-6 border border-transparent shadow-sm text-sm font-bold rounded-lg text-white bg-indigo-600 hover:bg-indigo-700 focus:outline-none focus:ring-2 focus:ring-offset-2 focus:ring-indigo-500 transition-colors"
                    >
                        <Plus size={18} class="mr-2" />
                        Create Project
                    </button>
                </div>
            </div>
        </section>
    {/if}
</div>
