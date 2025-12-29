import '@testing-library/jest-dom';
import { vi } from 'vitest';

// Mock fetch
global.fetch = vi.fn();

// Mock window functions
global.confirm = vi.fn(() => true);
global.alert = vi.fn();
