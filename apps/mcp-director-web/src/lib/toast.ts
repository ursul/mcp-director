import { writable } from 'svelte/store';

export type ToastLevel = 'info' | 'success' | 'warning' | 'error';

export type Toast = {
    id: number;
    message: string;
    level: ToastLevel;
};

const store = writable<Toast[]>([]);
let nextId = 1;

export function addToast(message: string, level: ToastLevel = 'info', timeoutMs = 4000): number {
    const id = nextId++;
    store.update((toasts) => [...toasts, { id, message, level }]);
    if (timeoutMs > 0) {
        setTimeout(() => removeToast(id), timeoutMs);
    }
    return id;
}

export function removeToast(id: number): void {
    store.update((toasts) => toasts.filter((toast) => toast.id !== id));
}

export const toastStore = {
    subscribe: store.subscribe
};
