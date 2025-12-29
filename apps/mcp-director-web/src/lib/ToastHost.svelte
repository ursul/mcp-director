<script lang="ts">
  import { toastStore, removeToast, type ToastLevel } from '$lib/toast';

  const levelStyles: Record<ToastLevel, string> = {
    info: 'bg-slate-900 text-white',
    success: 'bg-emerald-600 text-white',
    warning: 'bg-amber-500 text-amber-950',
    error: 'bg-rose-600 text-white'
  };
</script>

<div class="fixed top-4 right-4 z-50 flex flex-col gap-3" aria-live="polite">
  {#each $toastStore as toast (toast.id)}
    <div class={`pointer-events-auto flex min-w-[260px] max-w-sm items-start justify-between gap-3 rounded-xl px-4 py-3 text-sm shadow-xl ${levelStyles[toast.level]}`}>
      <span class="leading-snug">{toast.message}</span>
      <button
        type="button"
        class="text-xs uppercase tracking-wide opacity-70 hover:opacity-100"
        on:click={() => removeToast(toast.id)}
      >
        Close
      </button>
    </div>
  {/each}
</div>
