import { describe, it, expect, vi, beforeEach } from 'vitest';

vi.mock('./auth', () => ({
    authRequired: { set: vi.fn() },
    getCsrfToken: vi.fn(() => '')
}));

import { authRequired, getCsrfToken } from './auth';
import * as api from './api';

const jsonHeaders = {
    get: (name) => (name === 'content-type' ? 'application/json' : null)
};

const fetchMock = fetch as unknown as ReturnType<typeof vi.fn>;

function mockJsonResponse(data) {
    fetchMock.mockResolvedValue({
        ok: true,
        status: 200,
        headers: jsonHeaders,
        json: () => Promise.resolve(data)
    });
}

function mockTextResponse({ ok, status, statusText, contentType, text }) {
    fetchMock.mockResolvedValue({
        ok,
        status,
        statusText,
        headers: {
            get: (name) => (name === 'content-type' ? contentType : null)
        },
        text: () => Promise.resolve(text)
    });
}

describe('api', () => {
    beforeEach(() => {
        vi.clearAllMocks();
    });

    it('getBackends calls fetch with correct URL', async () => {
        const mockData = [{ name: 'test-backend' }];
        mockJsonResponse(mockData);

        const result = await api.getBackends();

        expect(fetchMock).toHaveBeenCalledWith('/api/servers', {
            method: 'GET',
            headers: { Accept: 'application/json' },
            credentials: 'include'
        });
        expect(result).toEqual(mockData);
    });

    it('addBackend calls fetch with POST method and body', async () => {
        const mockData = { success: true };
        mockJsonResponse(mockData);
        getCsrfToken.mockReturnValue('csrf-token');

        const name = 'new-server';
        const config = { type: 'stdio' };
        const result = await api.addBackend(name, config);

        expect(fetchMock).toHaveBeenCalledWith('/api/servers', {
            method: 'POST',
            headers: {
                Accept: 'application/json',
                'Content-Type': 'application/json',
                'X-CSRF-Token': 'csrf-token'
            },
            credentials: 'include',
            body: JSON.stringify({ name, config })
        });
        expect(result).toEqual(mockData);
    });

    it('removeBackend calls fetch with DELETE method', async () => {
        const mockData = { success: true };
        mockJsonResponse(mockData);
        getCsrfToken.mockReturnValue('csrf-token');

        const name = 'old-server';
        const result = await api.removeBackend(name);

        expect(fetchMock).toHaveBeenCalledWith(`/api/servers/${encodeURIComponent(name)}`, {
            method: 'DELETE',
            headers: { Accept: 'application/json', 'X-CSRF-Token': 'csrf-token' },
            credentials: 'include'
        });
        expect(result).toEqual(mockData);
    });

    it('getTools calls fetch with correct URL', async () => {
        const mockData = [];
        mockJsonResponse(mockData);

        await api.getTools();
        expect(fetchMock).toHaveBeenCalledWith('/api/tools', {
            method: 'GET',
            headers: { Accept: 'application/json' },
            credentials: 'include'
        });
    });

    it('getTools includes disabled query parameter', async () => {
        const mockData = [];
        mockJsonResponse(mockData);

        await api.getTools({ includeDisabled: true });
        expect(fetchMock).toHaveBeenCalledWith('/api/tools?include_disabled=true', {
            method: 'GET',
            headers: { Accept: 'application/json' },
            credentials: 'include'
        });
    });

    it('getClients calls fetch with correct URL', async () => {
        const mockData = [];
        mockJsonResponse(mockData);

        await api.getClients();
        expect(fetchMock).toHaveBeenCalledWith('/api/clients', {
            method: 'GET',
            headers: { Accept: 'application/json' },
            credentials: 'include'
        });
    });

    it('getConfig calls fetch with correct URL', async () => {
        const mockData = {};
        mockJsonResponse(mockData);

        await api.getConfig();
        expect(fetchMock).toHaveBeenCalledWith('/api/config', {
            method: 'GET',
            headers: { Accept: 'application/json' },
            credentials: 'include'
        });
    });

    it('returns unauthorized status and flags authRequired', async () => {
        fetchMock.mockResolvedValue({
            ok: false,
            status: 401,
            headers: jsonHeaders,
            json: () => Promise.resolve({ status: 'error' })
        });

        const result = await api.getConfig();
        expect(result).toEqual({ status: 'unauthorized' });
        expect(authRequired.set).toHaveBeenCalledWith(true);
    });

    it('returns null on 204 response', async () => {
        fetchMock.mockResolvedValue({
            ok: true,
            status: 204,
            headers: jsonHeaders,
            json: () => Promise.resolve({})
        });

        const result = await api.getConfig();
        expect(result).toBeNull();
        expect(authRequired.set).toHaveBeenCalledWith(false);
    });

    it('adds csrf header when token is set', async () => {
        getCsrfToken.mockReturnValue('csrf-token');
        mockJsonResponse({ status: 'ok' });

        await api.updateConfig({ version: '1.0' });

        expect(fetchMock).toHaveBeenCalledWith('/api/config', {
            method: 'POST',
            headers: {
                Accept: 'application/json',
                'X-CSRF-Token': 'csrf-token',
                'Content-Type': 'application/json'
            },
            credentials: 'include',
            body: JSON.stringify({ version: '1.0' })
        });
    });

    it('handles non-json error responses', async () => {
        mockTextResponse({
            ok: false,
            status: 500,
            statusText: 'Server Error',
            contentType: 'text/plain',
            text: 'Boom'
        });

        const result = await api.getBackends();
        expect(result).toEqual({ status: 'error', message: 'Boom' });
    });

    it('handles error responses with non-object payload', async () => {
        fetchMock.mockResolvedValue({
            ok: false,
            status: 500,
            statusText: 'Server Error',
            headers: jsonHeaders,
            json: () => Promise.resolve([])
        });

        const result = await api.getBackends();
        expect(result).toEqual({ status: 'error', message: 'Server Error' });
    });
});
