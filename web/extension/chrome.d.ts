/** The part of Chrome's extension API that is used here. */
declare namespace chrome {
  interface Event<F> {
    addListener(listener: F): void;
  }
  namespace tabs {
    interface Tab {
      id?: number;
      url?: string;
      title?: string;
      status?: string;
    }
    function query(q: { active: boolean; currentWindow: boolean }): Promise<Tab[]>;
  }
  namespace scripting {
    function executeScript<T>(of: { target: { tabId: number }; func: () => T; injectImmediately?: boolean }): Promise<{ result?: T }[]>;
  }
  namespace storage {
    const local: {
      get(key: string): Promise<Record<string, unknown>>;
      set(items: Record<string, unknown>): Promise<void>;
      remove(key: string): Promise<void>;
      setAccessLevel(of: { accessLevel: 'TRUSTED_CONTEXTS' }): Promise<void>;
    };
  }
  namespace permissions {
    function request(of: { origins: string[] }): Promise<boolean>;
    function remove(of: { origins: string[] }): Promise<boolean>;
  }
  namespace runtime {
    function sendMessage<T>(message: unknown): Promise<T>;
    function openOptionsPage(): Promise<void>;
    const onMessage: Event<(message: unknown, sender: unknown, reply: (answer: unknown) => void) => boolean | undefined>;
    const onInstalled: Event<(details: { reason: string }) => void>;
  }
  namespace action {
    function setBadgeText(of: { tabId: number; text: string }): Promise<void>;
  }
}
