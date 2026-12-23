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
    function registerContentScripts(scripts: { id: string; matches: string[]; js: string[] }[]): Promise<void>;
    function unregisterContentScripts(of: { ids: string[] }): Promise<void>;
    function getRegisteredContentScripts(of: { ids: string[] }): Promise<unknown[]>;
  }
  namespace storage {
    interface Area {
      get(key: string): Promise<Record<string, unknown>>;
      set(items: Record<string, unknown>): Promise<void>;
      remove(key: string): Promise<void>;
      setAccessLevel(of: { accessLevel: 'TRUSTED_CONTEXTS' }): Promise<void>;
    }
    const local: Area;
    const session: Area;
    const onChanged: Event<() => void> & { removeListener(listener: () => void): void };
  }
  namespace permissions {
    interface Of {
      origins: string[];
      permissions?: string[];
    }
    function request(of: Of): Promise<boolean>;
    function remove(of: Of): Promise<boolean>;
    function contains(of: Of): Promise<boolean>;
    const onAdded: Event<() => void>;
  }
  /** Not there until the person connects Kindle. */
  const alarms:
    | undefined
    | {
        create(name: string, of: { periodInMinutes: number }): Promise<void>;
        get(name: string): Promise<unknown>;
        clear(name: string): Promise<boolean>;
        onAlarm: Event<(alarm: { name: string }) => void> & { hasListener(listener: unknown): boolean };
      };
  namespace offscreen {
    function createDocument(of: { url: string; reasons: 'DOM_PARSER'[]; justification: string }): Promise<void>;
    function closeDocument(): Promise<void>;
  }
  namespace declarativeNetRequest {
    function updateSessionRules(of: { removeRuleIds: number[]; addRules?: object[] }): Promise<void>;
  }
  namespace runtime {
    function sendMessage<T>(message: unknown): Promise<T>;
    const id: string;
    function openOptionsPage(): Promise<void>;
    function getURL(path: string): string;
    function getContexts(of: { contextTypes: 'OFFSCREEN_DOCUMENT'[] }): Promise<unknown[]>;
    const onStartup: Event<() => void>;
    const onMessage: Event<(message: unknown, sender: { url?: string }, reply: (answer: unknown) => void) => boolean | undefined>;
    const onInstalled: Event<(details: { reason: string }) => void>;
  }
  namespace action {
    function setBadgeText(of: { tabId: number; text: string }): Promise<void>;
  }
}
