<script lang="ts">
  import '../app.css';
  import { 
    LayoutDashboard, 
    Server, 
    Wrench, 
    Users,
    Link2,
    BookOpen,
    Briefcase, 
    UserCircle, 
    Settings,
    Github,
    Menu,
    X
  } from 'lucide-svelte';
  import { page } from '$app/stores';
  import { authRequired } from '$lib/auth';
  import { getConfig, login } from '$lib/api';
  import ToastHost from '$lib/ToastHost.svelte';

  let isMenuOpen = false;
  let username = 'admin';
  let password = '';
  let loginError = '';
  let loggingIn = false;

  const navItems = [
    { href: '/', label: 'Dashboard', icon: LayoutDashboard },
    { href: '/endpoints', label: 'Endpoints', icon: Link2 },
    { href: '/catalog', label: 'Catalog', icon: BookOpen },
    { href: '/servers', label: 'Servers', icon: Server },
    { href: '/tools', label: 'Tools', icon: Wrench },
    { href: '/clients', label: 'Clients', icon: Users },
    { href: '/projects', label: 'Projects', icon: Briefcase },
    { href: '/profiles', label: 'Profiles', icon: UserCircle },
    { href: '/config', label: 'Config', icon: Settings },
  ];

  function toggleMenu() {
    isMenuOpen = !isMenuOpen;
  }

  async function handleLogin() {
    loginError = '';
    loggingIn = true;
    const res = await login(username, password);
    if (res?.status === 'ok') {
      await getConfig();
      authRequired.set(false);
      password = '';
      loggingIn = false;
      return;
    }
    loginError = res?.status === 'unauthorized' ? 'Invalid credentials.' : (res?.message || 'Login failed.');
    loggingIn = false;
  }
</script>

<div class="min-h-screen bg-gray-50 flex flex-col">
  <ToastHost />
  {#if $authRequired}
    <div class="fixed inset-0 z-50 flex items-center justify-center bg-gray-900/40 px-4">
      <div class="w-full max-w-md rounded-2xl bg-white p-6 shadow-xl">
        <div class="text-lg font-semibold text-gray-900">Sign in to MCP Director</div>
        <p class="mt-1 text-sm text-gray-500">Enter the admin credentials configured in your server settings.</p>
        {#if loginError}
          <div class="mt-4 rounded-lg border border-red-200 bg-red-50 px-3 py-2 text-sm text-red-700">
            {loginError}
          </div>
        {/if}
        <form class="mt-4 space-y-4" on:submit|preventDefault={handleLogin}>
          <div>
            <label for="auth-username" class="block text-sm font-medium text-gray-700">Username</label>
            <input
              id="auth-username"
              type="text"
              bind:value={username}
              class="mt-1 w-full rounded-lg border border-gray-300 px-3 py-2 text-sm shadow-sm focus:border-indigo-500 focus:ring-indigo-500"
            />
          </div>
          <div>
            <label for="auth-password" class="block text-sm font-medium text-gray-700">Password</label>
            <input
              id="auth-password"
              type="password"
              bind:value={password}
              class="mt-1 w-full rounded-lg border border-gray-300 px-3 py-2 text-sm shadow-sm focus:border-indigo-500 focus:ring-indigo-500"
            />
          </div>
          <button
            type="submit"
            class="w-full rounded-lg bg-indigo-600 px-4 py-2 text-sm font-semibold text-white shadow-sm hover:bg-indigo-700 transition-colors disabled:opacity-60"
            disabled={loggingIn}
          >
            {loggingIn ? 'Signing in...' : 'Sign in'}
          </button>
        </form>
      </div>
    </div>
  {/if}
  <!-- Top Navigation -->
  <nav class="bg-white border-b border-gray-200 sticky top-0 z-30">
    <div class="max-w-7xl mx-auto px-4 sm:px-6 lg:px-8">
      <div class="flex justify-between h-16">
        <div class="flex">
          <div class="flex-shrink-0 flex items-center">
            <span class="text-xl font-bold text-indigo-600 tracking-tight">MCP Director</span>
          </div>
          <div class="hidden sm:ml-8 sm:flex sm:space-x-8">
            {#each navItems as item}
              <a
                href={item.href}
                class="inline-flex items-center px-1 pt-1 border-b-2 text-sm font-medium transition-colors duration-200 {$page.url.pathname === item.href ? 'border-indigo-500 text-gray-900' : 'border-transparent text-gray-500 hover:border-gray-300 hover:text-gray-700'}"
              >
                <svelte:component this={item.icon} size={18} class="mr-2" />
                {item.label}
              </a>
            {/each}
          </div>
        </div>
        
        <!-- Mobile menu button -->
        <div class="flex items-center sm:hidden">
          <button
            on:click={toggleMenu}
            class="inline-flex items-center justify-center p-2 rounded-md text-gray-400 hover:text-gray-500 hover:bg-gray-100 focus:outline-none focus:ring-2 focus:ring-inset focus:ring-indigo-500"
          >
            {#if isMenuOpen}
              <X size={24} />
            {:else}
              <Menu size={24} />
            {/if}
          </button>
        </div>
      </div>
    </div>

    <!-- Mobile menu -->
    {#if isMenuOpen}
      <div class="sm:hidden">
        <div class="pt-2 pb-3 space-y-1">
          {#each navItems as item}
            <a
              href={item.href}
              on:click={() => isMenuOpen = false}
              class="block pl-3 pr-4 py-2 border-l-4 text-base font-medium {$page.url.pathname === item.href ? 'bg-indigo-50 border-indigo-500 text-indigo-700' : 'border-transparent text-gray-500 hover:bg-gray-50 hover:border-gray-300 hover:text-gray-700'}"
            >
              <div class="flex items-center">
                <svelte:component this={item.icon} size={20} class="mr-3" />
                {item.label}
              </div>
            </a>
          {/each}
        </div>
      </div>
    {/if}
  </nav>

  <!-- Main Content -->
  <main class="flex-grow py-8">
    <div class="max-w-7xl mx-auto px-4 sm:px-6 lg:px-8">
      <slot />
    </div>
  </main>

  <!-- Footer -->
  <footer class="bg-white border-t border-gray-200 py-6">
    <div class="max-w-7xl mx-auto px-4 sm:px-6 lg:px-8">
      <div class="flex items-center justify-center gap-3 text-sm text-gray-500">
        <span>&copy; {new Date().getFullYear()} MCP Director. MIT License.</span>
        <a
          href="https://github.com/ursul/mcp-director"
          target="_blank"
          rel="noreferrer"
          class="inline-flex items-center justify-center rounded-full p-1 text-gray-500 hover:text-gray-700 transition-colors"
          aria-label="MCP Director on GitHub"
        >
          <Github size={18} />
        </a>
      </div>
    </div>
  </footer>
</div>

<style>
  :global(body) {
    margin: 0;
    font-family: 'Inter', system-ui, -apple-system, sans-serif;
  }
</style>
