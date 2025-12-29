<script lang="ts">
    import { onMount } from 'svelte';
    import { getConfig, updateConfig, reloadConfig } from '$lib/api';
    import { Settings, Save, RefreshCw, Undo2, AlertCircle, CheckCircle2, Loader2 } from 'lucide-svelte';

    let config = null;
    let configJson = '';
    let error = '';
    let status = '';
    let loading = true;

    onMount(async () => {
        await loadConfig();
    });

    async function loadConfig() {
        loading = true;
        try {
            const res = await getConfig();
            if (res?.status === 'unauthorized') {
                return;
            }
            if (res.status === 'ok') {
                config = res.config;
                configJson = JSON.stringify(config, null, 2);
                error = '';
            } else {
                error = res.message;
            }
        } catch (e) {
            error = e.toString();
        } finally {
            loading = false;
        }
    }

    async function handleSave() {
        try {
            const updatedConfig = JSON.parse(configJson);
            const res = await updateConfig(updatedConfig);
            if (res?.status === 'unauthorized') {
                return;
            }
            if (res.status === 'ok') {
                status = 'Config saved and reloaded successfully!';
                error = '';
                setTimeout(() => status = '', 5000);
                await loadConfig();
            } else {
                error = res.message;
                status = '';
            }
        } catch (e) {
            error = 'Invalid JSON: ' + e.message;
        }
    }

    async function handleReload() {
        try {
            const res = await reloadConfig();
            if (res?.status === 'unauthorized') {
                return;
            }
            status = 'Reload signal sent successfully';
            setTimeout(() => status = '', 5000);
        } catch (e) {
            error = e.toString();
        }
    }
</script>

<svelte:head>
    <title>Configuration | MCP Director</title>
</svelte:head>

<div class="space-y-8">
    <header>
        <h1 class="text-3xl font-extrabold text-gray-900 tracking-tight">Configuration</h1>
        <p class="mt-2 text-sm text-gray-600">Advanced editor for your system configuration (JSON format).</p>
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

    {#if status}
        <div class="bg-green-50 border-l-4 border-green-400 p-4 rounded-md animate-in fade-in slide-in-from-top-1">
            <div class="flex">
                <CheckCircle2 class="text-green-400 h-5 w-5" />
                <div class="ml-3">
                    <p class="text-sm text-green-700 font-medium">{status}</p>
                </div>
            </div>
        </div>
    {/if}

    <div class="bg-white shadow-sm rounded-xl border border-gray-200 overflow-hidden">
        <div class="px-6 py-4 border-b border-gray-200 bg-gray-50 flex items-center justify-between">
            <div class="flex items-center text-sm font-semibold text-gray-700">
                <Settings size={18} class="mr-2 text-indigo-600" />
                config.json
            </div>
            {#if loading}
                <Loader2 size={16} class="animate-spin text-gray-400" />
            {/if}
        </div>
        
        <div class="p-0">
            <textarea 
                bind:value={configJson} 
                rows="20" 
                spellcheck="false"
                class="block w-full border-0 focus:ring-0 font-mono text-sm p-6 bg-gray-950 text-gray-300 min-h-[500px] resize-y"
                placeholder="Paste your JSON configuration here..."
            ></textarea>
        </div>

        <div class="px-6 py-4 border-t border-gray-200 bg-gray-50 flex flex-wrap gap-4">
            <button 
                on:click={handleSave} 
                class="inline-flex items-center px-4 py-2 border border-transparent text-sm font-bold rounded-lg shadow-sm text-white bg-indigo-600 hover:bg-indigo-700 focus:outline-none focus:ring-2 focus:ring-offset-2 focus:ring-indigo-500 transition-colors"
            >
                <Save size={18} class="mr-2" />
                Save & Apply
            </button>
            <button 
                on:click={handleReload} 
                class="inline-flex items-center px-4 py-2 border border-gray-300 text-sm font-medium rounded-lg text-gray-700 bg-white hover:bg-gray-50 focus:outline-none focus:ring-2 focus:ring-offset-2 focus:ring-indigo-500 transition-colors shadow-sm"
            >
                <RefreshCw size={18} class="mr-2" />
                Reload from File
            </button>
            <button 
                on:click={loadConfig} 
                class="inline-flex items-center px-4 py-2 border border-gray-300 text-sm font-medium rounded-lg text-gray-700 bg-white hover:bg-gray-50 focus:outline-none focus:ring-2 focus:ring-offset-2 focus:ring-indigo-500 transition-colors shadow-sm"
            >
                <Undo2 size={18} class="mr-2" />
                Reset Changes
            </button>
        </div>
    </div>
</div>
