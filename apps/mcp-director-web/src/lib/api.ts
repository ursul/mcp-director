import { authRequired, getCsrfToken } from './auth';

const API_BASE = '/api';

type RequestOptions = {
    csrf?: boolean;
};

type ToolQueryOptions = {
    includeDisabled?: boolean;
};

async function parseResponse(res: Response): Promise<unknown> {
    if (res.status === 204) {
        return null;
    }
    const contentType = res.headers?.get?.('content-type') || '';
    if (contentType.includes('application/json')) {
        return res.json();
    }
    const text = await res.text();
    if (!text) {
        return null;
    }
    try {
        return JSON.parse(text);
    } catch {
        return { status: res.ok ? 'ok' : 'error', message: text };
    }
}

function isStateChanging(method: string): boolean {
    return ['POST', 'PUT', 'PATCH', 'DELETE'].includes(method.toUpperCase());
}

async function request(
    path: string,
    method: string = 'GET',
    body: unknown = null,
    options: RequestOptions = {}
): Promise<any> {
    const headers: Record<string, string> = { Accept: 'application/json' };
    if (options.csrf !== false && isStateChanging(method)) {
        const csrfToken = getCsrfToken();
        if (csrfToken) {
            headers['X-CSRF-Token'] = csrfToken;
        }
    }
    const fetchOptions: RequestInit = { method, headers, credentials: 'include' };
    if (body !== null && body !== undefined) {
        (fetchOptions.headers as Record<string, string>)['Content-Type'] = 'application/json';
        fetchOptions.body = JSON.stringify(body);
    }
    const res = await fetch(`${API_BASE}${path}`, fetchOptions);
    if (res.status === 401) {
        authRequired.set(true);
        return { status: 'unauthorized' };
    }
    const payload = await parseResponse(res);
    if (res.ok) {
        authRequired.set(false);
        return payload;
    }
    if (payload && typeof payload === 'object' && !Array.isArray(payload)) {
        return {
            status: payload.status ?? 'error',
            message: payload.message ?? res.statusText,
            ...payload
        };
    }
    return { status: 'error', message: res.statusText || 'Request failed' };
}

export function login(username: string, password: string) {
    return request('/login', 'POST', { username, password }, { csrf: false });
}
export function enableAuth(username: string, password: string) {
    return request('/auth/enable', 'POST', { username, password });
}

export function getBackends() { return request('/servers'); }
export function getBackendStatus(name: string) { return request(`/servers/${encodeURIComponent(name)}/status`); }
export function addBackend(name: string, config: unknown) { return request('/servers', 'POST', { name, config }); }
export function removeBackend(name: string) { return request(`/servers/${encodeURIComponent(name)}`, 'DELETE'); }

export function getTools(options: ToolQueryOptions = {}) {
    const params = new URLSearchParams();
    if (options.includeDisabled) {
        params.set('include_disabled', 'true');
    }
    const suffix = params.toString() ? `?${params.toString()}` : '';
    return request(`/tools${suffix}`);
}
export function getCatalog() { return request('/catalog'); }

export function getProjects() { return request('/projects'); }
export function addProject(name: string, config: unknown) { return request('/projects', 'POST', { name, config }); }
export function removeProject(name: string) { return request(`/projects/${encodeURIComponent(name)}`, 'DELETE'); }

export function getClients() { return request('/clients'); }

export function getProfiles() { return request('/profiles'); }
export function addProfile(name: string, config: unknown) { return request('/profiles', 'POST', { name, config }); }
export function removeProfile(name: string) { return request(`/profiles/${encodeURIComponent(name)}`, 'DELETE'); }
export function getConfig() { return request('/config'); }
export function updateConfig(config: unknown) { return request('/config', 'POST', config); }
export function reloadConfig() { return request('/config/reload', 'POST'); }
