import { create } from "zustand";

/**
 * A mailbox whose password the server refused. The central backend event puts it here, and the
 * question dialog asks for the new password without leaving the app.
 */
export interface PasswordPrompt {
  accountId: string;
  email: string;
  message: string;
}

interface State {
  pending: PasswordPrompt | null;
  ask: (prompt: PasswordPrompt) => void;
  answer: () => void;
}

export const usePasswordPrompt = create<State>()((set) => ({
  pending: null,
  // Only one password question at a time; a second failure replaces the first.
  ask: (pending) => set({ pending }),
  answer: () => set({ pending: null }),
}));
