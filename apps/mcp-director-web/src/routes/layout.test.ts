import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { get } from 'svelte/store';
import Layout from './+layout.svelte';

const { authRequired, login, getConfig } = vi.hoisted(() => {
  const createStore = (initialValue) => {
    let value = initialValue;
    const subscribers = new Set();
    return {
      subscribe(callback) {
        callback(value);
        subscribers.add(callback);
        return () => subscribers.delete(callback);
      },
      set(nextValue) {
        value = nextValue;
        subscribers.forEach((callback) => callback(value));
      },
      update(updater) {
        value = updater(value);
        subscribers.forEach((callback) => callback(value));
      }
    };
  };

  return {
    authRequired: createStore(false),
    login: vi.fn(),
    getConfig: vi.fn()
  };
});

// Mock $app/stores
vi.mock('$app/stores', () => {
  return {
    page: {
      subscribe: (fn) => {
        fn({ url: { pathname: '/' } });
        return () => {};
      }
    }
  };
});

vi.mock('$lib/auth', () => ({
  authRequired
}));

vi.mock('$lib/api', () => ({
  login,
  getConfig
}));

describe('Layout', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    authRequired.set(false);
  });

  it('renders navigation links', () => {
    render(Layout);
    
    expect(screen.getByText('Dashboard')).toBeInTheDocument();
    expect(screen.getByText('Servers')).toBeInTheDocument();
    expect(screen.getByText('Tools')).toBeInTheDocument();
    expect(screen.getByText('Clients')).toBeInTheDocument();
    expect(screen.getByText('Endpoints')).toBeInTheDocument();
    expect(screen.getByText('Projects')).toBeInTheDocument();
    expect(screen.getByText('Profiles')).toBeInTheDocument();
    expect(screen.getByText('Config')).toBeInTheDocument();
  });

  it('shows the logo', () => {
    render(Layout);
    expect(screen.getByText('MCP Director')).toBeInTheDocument();
  });

  it('toggles the mobile menu', async () => {
    render(Layout);

    const menuButton = screen.getByRole('button');
    await fireEvent.click(menuButton);

    expect(screen.getAllByText('Dashboard').length).toBeGreaterThan(1);

    await fireEvent.click(menuButton);
    await waitFor(() => {
      expect(screen.getAllByText('Dashboard').length).toBe(1);
    });
  });

  it('shows login error on invalid credentials', async () => {
    authRequired.set(true);
    login.mockResolvedValue({ status: 'unauthorized' });

    render(Layout);

    await fireEvent.input(screen.getByLabelText('Username'), { target: { value: 'admin' } });
    await fireEvent.input(screen.getByLabelText('Password'), { target: { value: 'bad' } });
    await fireEvent.click(screen.getByText('Sign in'));

    await waitFor(() => {
      expect(screen.getByText('Invalid credentials.')).toBeInTheDocument();
    });

    expect(login).toHaveBeenCalledWith('admin', 'bad');
  });

  it('clears authRequired on successful login', async () => {
    authRequired.set(true);
    login.mockResolvedValue({ status: 'ok' });
    getConfig.mockResolvedValue({ status: 'ok' });

    render(Layout);

    await fireEvent.input(screen.getByLabelText('Username'), { target: { value: 'admin' } });
    await fireEvent.input(screen.getByLabelText('Password'), { target: { value: 'secret' } });
    await fireEvent.click(screen.getByText('Sign in'));

    await waitFor(() => {
      expect(login).toHaveBeenCalledWith('admin', 'secret');
    });

    expect(get(authRequired)).toBe(false);
    expect(getConfig).toHaveBeenCalled();
  });
});
