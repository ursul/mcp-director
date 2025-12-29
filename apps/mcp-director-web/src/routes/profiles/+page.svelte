<script lang="ts">
    import { onMount } from 'svelte';
    import { getConfig, updateConfig } from '$lib/api';
    import { UserCircle, Plus, Trash2, ShieldCheck, ShieldAlert, AlertCircle, Loader2, Pencil, Gauge } from 'lucide-svelte';

    let profiles = [];
    let configData = null;
    let availableProjects = [];
    let newProfileName = '';
    let whitelist = '*';
    let blacklist = '';
    let rateLimit = '';
    let logRequests = false;
    let authEnabled = false;
    let authToken = '';
    let allowAllServers = true;
    let allowedProjects = [];
    let editingName = '';
    let editProfile = {
        name: '',
        whitelist: '',
        blacklist: '',
        rateLimit: '',
        logRequests: false,
        authEnabled: false,
        authToken: '',
        allowAllServers: true,
        allowedProjects: []
    };
    let error = '';
    let loading = true;

    function parseList(value) {
        return value.split(',').map((item) => item.trim()).filter((item) => item);
    }

    function buildProfileConfig(form) {
        const config = {
            tools_whitelist: parseList(form.whitelist),
            tools_blacklist: parseList(form.blacklist),
            log_requests: Boolean(form.logRequests),
            rate_limit: null,
            allowed_projects: [],
            allow_all_servers: Boolean(form.allowAllServers)
        };

        const rate = Number(form.rateLimit);
        if (!Number.isNaN(rate) && rate > 0) {
            config.rate_limit = { requests_per_minute: rate };
        }

        if (form.authEnabled) {
            config.auth = {
                enabled: true,
                token: (form.authToken || '').trim()
            };
        }

        if (!config.allow_all_servers) {
            config.allowed_projects = [...(form.allowedProjects || [])];
        }

        return config;
    }

    function formatList(list) {
        if (!list || list.length === 0) {
            return 'none';
        }
        return list.join(', ');
    }

    function formatProjects(config) {
        if (config?.allow_all_servers) {
            return 'all';
        }
        return formatList(config?.allowed_projects);
    }

    function generateToken() {
        const bytes = new Uint8Array(24);
        if (globalThis.crypto?.getRandomValues) {
            globalThis.crypto.getRandomValues(bytes);
        } else {
            for (let i = 0; i < bytes.length; i += 1) {
                bytes[i] = Math.floor(Math.random() * 256);
            }
        }
        return Array.from(bytes)
            .map((byte) => byte.toString(16).padStart(2, '0'))
            .join('');
    }

    function validateAuth(form) {
        if (!form.authEnabled) {
            return '';
        }
        const token = (form.authToken || '').trim();
        if (!token) {
            return 'Profile token is required when authorization is enabled.';
        }
        return '';
    }

    async function loadData() {
        loading = true;
        error = '';
        try {
            const resp = await getConfig();
            if (resp?.status === 'unauthorized') {
                return;
            }
            if (!resp || resp.status !== 'ok') {
                throw new Error(resp?.message || 'Failed to load configuration');
            }
            configData = resp.config;
            profiles = Object.entries(configData.profiles || {}).map(([name, config]) => ({
                name,
                config
            }));
            availableProjects = Object.keys(configData.projects || {});
        } catch (e) {
            error = e.message || e.toString();
        } finally {
            loading = false;
        }
    }

    async function handleAddProfile() {
        if (!configData) {
            error = 'Configuration is not loaded yet.';
            return;
        }
        if (!newProfileName) {
            error = 'Profile name is required';
            return;
        }
        if (configData.profiles && configData.profiles[newProfileName]) {
            error = `Profile "${newProfileName}" already exists.`;
            return;
        }

        const nextConfig = {
            ...configData,
            profiles: {
                ...(configData.profiles || {}),
                [newProfileName]: buildProfileConfig({
                    whitelist,
                    blacklist,
                    rateLimit,
                    logRequests,
                    authEnabled,
                    authToken,
                    allowAllServers,
                    allowedProjects
                })
            }
        };

        try {
            const authError = validateAuth({ authEnabled, authToken });
            if (authError) {
                error = authError;
                return;
            }
            const res = await updateConfig(nextConfig);
            if (res?.status === 'unauthorized') {
                return;
            }
            if (res.status !== 'ok') {
                throw new Error(res.message || 'Failed to save profile');
            }
            newProfileName = '';
            whitelist = '*';
            blacklist = '';
            rateLimit = '';
            logRequests = false;
            authEnabled = false;
            authToken = '';
            allowAllServers = true;
            allowedProjects = [];
            error = '';
            await loadData();
        } catch (e) {
            error = e.message || e.toString();
        }
    }

    async function handleRemoveProfile(name) {
        if (!configData) {
            error = 'Configuration is not loaded yet.';
            return;
        }
        if (confirm(`Are you sure you want to remove profile ${name}?`)) {
            try {
                const { [name]: _removed, ...rest } = configData.profiles || {};
                const res = await updateConfig({
                    ...configData,
                    profiles: rest
                });
                if (res?.status === 'unauthorized') {
                    return;
                }
                if (res.status !== 'ok') {
                    throw new Error(res.message || 'Failed to remove profile');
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

    function startEdit(profile) {
        editingName = profile.name;
        editProfile = {
            name: profile.name,
            whitelist: (profile.config?.tools_whitelist || []).join(', '),
            blacklist: (profile.config?.tools_blacklist || []).join(', '),
            rateLimit: profile.config?.rate_limit?.requests_per_minute?.toString() || '',
            logRequests: Boolean(profile.config?.log_requests),
            authEnabled: Boolean(profile.config?.auth?.enabled),
            authToken: profile.config?.auth?.token || '',
            allowAllServers: profile.config?.allow_all_servers ?? true,
            allowedProjects: profile.config?.allowed_projects || []
        };
    }

    function cancelEdit() {
        editingName = '';
        editProfile = {
            name: '',
            whitelist: '',
            blacklist: '',
            rateLimit: '',
            logRequests: false,
            authEnabled: false,
            authToken: '',
            allowAllServers: true,
            allowedProjects: []
        };
    }

    async function handleUpdateProfile() {
        if (!configData || !editingName) {
            return;
        }

        const nextConfig = {
            ...configData,
            profiles: {
                ...(configData.profiles || {}),
                [editingName]: buildProfileConfig(editProfile)
            }
        };

        try {
            const authError = validateAuth(editProfile);
            if (authError) {
                error = authError;
                return;
            }
            const res = await updateConfig(nextConfig);
            if (res?.status === 'unauthorized') {
                return;
            }
            if (res.status !== 'ok') {
                throw new Error(res.message || 'Failed to save profile');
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
    <title>Profiles | MCP Director</title>
</svelte:head>

<div class="space-y-10">
    <header>
        <h1 class="text-3xl font-extrabold text-gray-900 tracking-tight">Client Profiles</h1>
        <p class="mt-2 text-sm text-gray-600">Configure access controls and restrictions for different clients.</p>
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

    {#if loading && profiles.length === 0}
        <div class="flex items-center justify-center py-12">
            <Loader2 class="animate-spin text-indigo-600 mr-2" size={24} />
            <span class="text-gray-600 font-medium">Loading profiles...</span>
        </div>
    {:else}
        <!-- Profiles List -->
        <div class="bg-white shadow-sm rounded-xl border border-gray-200 overflow-hidden">
            <table class="min-w-full divide-y divide-gray-200">
                <thead class="bg-gray-50">
                    <tr>
                        <th scope="col" class="px-6 py-3 text-left text-xs font-semibold text-gray-500 uppercase tracking-wider">Profile Name</th>
                        <th scope="col" class="px-6 py-3 text-left text-xs font-semibold text-gray-500 uppercase tracking-wider">Rules</th>
                        <th scope="col" class="px-6 py-3 text-right text-xs font-semibold text-gray-500 uppercase tracking-wider">Actions</th>
                    </tr>
                </thead>
                <tbody class="bg-white divide-y divide-gray-200">
                    {#each profiles as profile}
                        <tr class="hover:bg-gray-50 transition-colors">
                            <td class="px-6 py-4 whitespace-nowrap">
                                <div class="flex items-center">
                                    <div class="flex-shrink-0 h-8 w-8 bg-indigo-100 rounded-lg flex items-center justify-center text-indigo-600">
                                        <UserCircle size={18} />
                                    </div>
                                    <div class="ml-4">
                                        <div class="text-sm font-bold text-gray-900">{profile.name}</div>
                                    </div>
                                </div>
                            </td>
                            <td class="px-6 py-4 text-sm text-gray-600">
                                <div>Whitelist: {formatList(profile.config?.tools_whitelist)}</div>
                                <div>Blacklist: {formatList(profile.config?.tools_blacklist)}</div>
                                <div>Rate limit: {profile.config?.rate_limit?.requests_per_minute || 'none'}</div>
                                <div>Logging: {profile.config?.log_requests ? 'enabled' : 'disabled'}</div>
                                <div>Projects: {formatProjects(profile.config)}</div>
                                <div>Auth: {profile.config?.auth?.enabled ? 'token required' : 'open'}</div>
                            </td>
                            <td class="px-6 py-4 whitespace-nowrap text-right text-sm font-medium">
                                <button
                                    on:click={() => startEdit(profile)}
                                    class="text-indigo-600 hover:text-indigo-900 p-2 hover:bg-indigo-50 rounded-lg transition-colors"
                                    title="Edit Profile"
                                >
                                    <Pencil size={18} />
                                </button>
                                <button
                                    on:click={() => handleRemoveProfile(profile.name)}
                                    class="text-red-600 hover:text-red-900 p-2 hover:bg-red-50 rounded-lg transition-colors"
                                    title="Remove Profile"
                                >
                                    <Trash2 size={18} />
                                </button>
                            </td>
                        </tr>
                    {/each}
                    {#if profiles.length === 0}
                        <tr>
                            <td colspan="3" class="px-6 py-10 text-center text-sm text-gray-500 italic">
                                No profiles configured yet.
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
                        <h2 class="text-lg font-semibold text-gray-900">Edit Profile</h2>
                    </div>
                    <span class="text-sm font-medium text-gray-500">{editingName}</span>
                </div>
                <div class="p-6 space-y-6">
                    <div>
                        <label for="edit-profile-name" class="block text-sm font-medium text-gray-700 mb-1">Profile Name</label>
                        <input
                            id="edit-profile-name"
                            value={editProfile.name}
                            disabled
                            class="block w-full rounded-lg border-gray-200 bg-gray-50 shadow-sm sm:text-sm p-2.5 border text-gray-500"
                        />
                    </div>

                    <div class="grid grid-cols-1 gap-6 sm:grid-cols-2">
                        <div>
                            <label for="edit-whitelist" class="block text-sm font-medium text-gray-700 mb-1 flex items-center">
                                <ShieldCheck size={14} class="mr-1.5 text-green-500" /> Whitelist
                            </label>
                            <input
                                id="edit-whitelist"
                                type="text"
                                bind:value={editProfile.whitelist}
                                placeholder="*, filesystem/*"
                                class="block w-full rounded-lg border-gray-300 shadow-sm focus:ring-indigo-500 focus:border-indigo-500 sm:text-sm p-2.5 border"
                            />
                        </div>
                        <div>
                            <label for="edit-blacklist" class="block text-sm font-medium text-gray-700 mb-1 flex items-center">
                                <ShieldAlert size={14} class="mr-1.5 text-red-500" /> Blacklist
                            </label>
                            <input
                                id="edit-blacklist"
                                type="text"
                                bind:value={editProfile.blacklist}
                                placeholder="github/*"
                                class="block w-full rounded-lg border-gray-300 shadow-sm focus:ring-indigo-500 focus:border-indigo-500 sm:text-sm p-2.5 border"
                            />
                        </div>
                    </div>

                    <div class="grid grid-cols-1 gap-6 sm:grid-cols-2">
                        <div>
                            <label for="edit-rate" class="block text-sm font-medium text-gray-700 mb-1 flex items-center">
                                <Gauge size={14} class="mr-1.5 text-indigo-500" /> Rate limit (req/min)
                            </label>
                            <input
                                id="edit-rate"
                                type="number"
                                min="1"
                                bind:value={editProfile.rateLimit}
                                placeholder="e.g. 60"
                                class="block w-full rounded-lg border-gray-300 shadow-sm focus:ring-indigo-500 focus:border-indigo-500 sm:text-sm p-2.5 border"
                            />
                        </div>
                        <div class="flex items-center space-x-3 pt-6">
                            <input
                                id="edit-log-requests"
                                type="checkbox"
                                bind:checked={editProfile.logRequests}
                                class="h-4 w-4 text-indigo-600 focus:ring-indigo-500 border-gray-300 rounded"
                            />
                            <label for="edit-log-requests" class="text-sm font-medium text-gray-700">Log requests</label>
                        </div>
                        <div class="flex items-center space-x-3">
                            <input
                                id="edit-auth-enabled"
                                type="checkbox"
                                bind:checked={editProfile.authEnabled}
                                class="h-4 w-4 text-indigo-600 focus:ring-indigo-500 border-gray-300 rounded"
                            />
                            <label for="edit-auth-enabled" class="text-sm font-medium text-gray-700">Require token</label>
                        </div>
                    </div>

                    {#if editProfile.authEnabled}
                        <div>
                            <label for="edit-auth-token" class="block text-sm font-medium text-gray-700 mb-1">Profile token</label>
                            <div class="flex flex-col sm:flex-row gap-2">
                                <input
                                    id="edit-auth-token"
                                    type="text"
                                    bind:value={editProfile.authToken}
                                    placeholder="Click generate to create a token"
                                    class="block w-full rounded-lg border-gray-300 shadow-sm focus:ring-indigo-500 focus:border-indigo-500 sm:text-sm p-2.5 border"
                                />
                                <button
                                    type="button"
                                    on:click={() => (editProfile.authToken = generateToken())}
                                    class="inline-flex items-center justify-center px-4 py-2.5 rounded-lg border border-gray-300 bg-white text-sm font-semibold text-gray-700 hover:bg-gray-50 transition-colors"
                                >
                                    Generate token
                                </button>
                            </div>
                            <p class="mt-1 text-xs text-gray-500">Share this token with clients that should use the profile.</p>
                        </div>
                    {/if}

                    <div class="space-y-3">
                        <div class="flex items-center space-x-3">
                            <input
                                id="edit-allow-all"
                                type="checkbox"
                                bind:checked={editProfile.allowAllServers}
                                class="h-4 w-4 text-indigo-600 focus:ring-indigo-500 border-gray-300 rounded"
                            />
                            <label for="edit-allow-all" class="text-sm font-medium text-gray-700">Access all MCP servers</label>
                        </div>

                        {#if !editProfile.allowAllServers}
                            <div class="space-y-2">
                                <div class="text-sm font-medium text-gray-700">Allowed projects</div>
                                <div class="grid grid-cols-1 sm:grid-cols-2 gap-2">
                                    {#each availableProjects as project}
                                        <label class="flex items-center space-x-2 rounded-md border border-gray-200 px-3 py-2">
                                            <input
                                                type="checkbox"
                                                bind:group={editProfile.allowedProjects}
                                                value={project}
                                                class="h-4 w-4 text-indigo-600 focus:ring-indigo-500 border-gray-300 rounded"
                                            />
                                            <span class="text-sm text-gray-700">{project}</span>
                                        </label>
                                    {/each}
                                    {#if availableProjects.length === 0}
                                        <p class="text-xs text-gray-500 italic col-span-full">No projects configured yet.</p>
                                    {/if}
                                </div>
                            </div>
                        {/if}
                    </div>

                    <div class="pt-2 flex flex-col sm:flex-row gap-3">
                        <button
                            on:click={handleUpdateProfile}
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

        <!-- Add Profile Form -->
        <section class="bg-white shadow-sm rounded-xl border border-gray-200 overflow-hidden max-w-2xl">
            <div class="px-6 py-5 border-b border-gray-200 bg-gray-50 flex items-center">
                <Plus class="text-indigo-600 mr-3" size={20} />
                <h2 class="text-lg font-semibold text-gray-900">Create New Profile</h2>
            </div>
            <div class="p-6 space-y-6">
                <div>
                    <label for="add-profile-name" class="block text-sm font-medium text-gray-700 mb-1">Profile Name</label>
                    <input
                        id="add-profile-name"
                        type="text"
                        bind:value={newProfileName}
                        placeholder="e.g. read-only-user"
                        class="block w-full rounded-lg border-gray-300 shadow-sm focus:ring-indigo-500 focus:border-indigo-500 sm:text-sm p-2.5 border"
                    />
                </div>

                <div class="grid grid-cols-1 gap-6 sm:grid-cols-2">
                    <div>
                        <label for="add-whitelist" class="block text-sm font-medium text-gray-700 mb-1 flex items-center">
                            <ShieldCheck size={14} class="mr-1.5 text-green-500" /> Whitelist
                        </label>
                        <input
                            id="add-whitelist"
                            type="text"
                            bind:value={whitelist}
                            placeholder="*, filesystem/*"
                            class="block w-full rounded-lg border-gray-300 shadow-sm focus:ring-indigo-500 focus:border-indigo-500 sm:text-sm p-2.5 border"
                        />
                        <p class="mt-1 text-xs text-gray-500">Comma separated tools or patterns.</p>
                    </div>
                    <div>
                        <label for="add-blacklist" class="block text-sm font-medium text-gray-700 mb-1 flex items-center">
                            <ShieldAlert size={14} class="mr-1.5 text-red-500" /> Blacklist
                        </label>
                        <input
                            id="add-blacklist"
                            type="text"
                            bind:value={blacklist}
                            placeholder="github/*"
                            class="block w-full rounded-lg border-gray-300 shadow-sm focus:ring-indigo-500 focus:border-indigo-500 sm:text-sm p-2.5 border"
                        />
                        <p class="mt-1 text-xs text-gray-500">Explicitly forbidden tools.</p>
                    </div>
                </div>

                <div class="grid grid-cols-1 gap-6 sm:grid-cols-2">
                    <div>
                        <label for="add-rate" class="block text-sm font-medium text-gray-700 mb-1 flex items-center">
                            <Gauge size={14} class="mr-1.5 text-indigo-500" /> Rate limit (req/min)
                        </label>
                        <input
                            id="add-rate"
                            type="number"
                            min="1"
                            bind:value={rateLimit}
                            placeholder="e.g. 60"
                            class="block w-full rounded-lg border-gray-300 shadow-sm focus:ring-indigo-500 focus:border-indigo-500 sm:text-sm p-2.5 border"
                        />
                    </div>
                    <div class="flex items-center space-x-3 pt-6">
                        <input
                            id="add-log-requests"
                            type="checkbox"
                            bind:checked={logRequests}
                            class="h-4 w-4 text-indigo-600 focus:ring-indigo-500 border-gray-300 rounded"
                        />
                        <label for="add-log-requests" class="text-sm font-medium text-gray-700">Log requests</label>
                    </div>
                    <div class="flex items-center space-x-3">
                        <input
                            id="add-auth-enabled"
                            type="checkbox"
                            bind:checked={authEnabled}
                            class="h-4 w-4 text-indigo-600 focus:ring-indigo-500 border-gray-300 rounded"
                        />
                        <label for="add-auth-enabled" class="text-sm font-medium text-gray-700">Require token</label>
                    </div>
                </div>

                {#if authEnabled}
                    <div>
                        <label for="add-auth-token" class="block text-sm font-medium text-gray-700 mb-1">Profile token</label>
                        <div class="flex flex-col sm:flex-row gap-2">
                            <input
                                id="add-auth-token"
                                type="text"
                                bind:value={authToken}
                                placeholder="Click generate to create a token"
                                class="block w-full rounded-lg border-gray-300 shadow-sm focus:ring-indigo-500 focus:border-indigo-500 sm:text-sm p-2.5 border"
                            />
                            <button
                                type="button"
                                on:click={() => (authToken = generateToken())}
                                class="inline-flex items-center justify-center px-4 py-2.5 rounded-lg border border-gray-300 bg-white text-sm font-semibold text-gray-700 hover:bg-gray-50 transition-colors"
                            >
                                Generate token
                            </button>
                        </div>
                        <p class="mt-1 text-xs text-gray-500">Share this token with clients that should use the profile.</p>
                    </div>
                {/if}

                <div class="space-y-3">
                    <div class="flex items-center space-x-3">
                        <input
                            id="add-allow-all"
                            type="checkbox"
                            bind:checked={allowAllServers}
                            class="h-4 w-4 text-indigo-600 focus:ring-indigo-500 border-gray-300 rounded"
                        />
                        <label for="add-allow-all" class="text-sm font-medium text-gray-700">Access all MCP servers</label>
                    </div>

                    {#if !allowAllServers}
                        <div class="space-y-2">
                            <div class="text-sm font-medium text-gray-700">Allowed projects</div>
                            <div class="grid grid-cols-1 sm:grid-cols-2 gap-2">
                                {#each availableProjects as project}
                                    <label class="flex items-center space-x-2 rounded-md border border-gray-200 px-3 py-2">
                                        <input
                                            type="checkbox"
                                            bind:group={allowedProjects}
                                            value={project}
                                            class="h-4 w-4 text-indigo-600 focus:ring-indigo-500 border-gray-300 rounded"
                                        />
                                        <span class="text-sm text-gray-700">{project}</span>
                                    </label>
                                {/each}
                                {#if availableProjects.length === 0}
                                    <p class="text-xs text-gray-500 italic col-span-full">No projects configured yet.</p>
                                {/if}
                            </div>
                        </div>
                    {/if}
                </div>

                <div class="pt-2">
                    <button
                        on:click={handleAddProfile}
                        class="w-full sm:w-auto inline-flex justify-center items-center py-2.5 px-6 border border-transparent shadow-sm text-sm font-bold rounded-lg text-white bg-indigo-600 hover:bg-indigo-700 focus:outline-none focus:ring-2 focus:ring-offset-2 focus:ring-indigo-500 transition-colors"
                    >
                        <Plus size={18} class="mr-2" />
                        Create Profile
                    </button>
                </div>
            </div>
        </section>
    {/if}
</div>
