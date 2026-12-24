/** The part of Chrome's extension API that is used here. */
declare namespace chrome {
  interface Event<F> {
    addListener(listener: F): void;
  }
  namespace tabs {
    interface Tab {
      id?: number;
      index: number;
      url?: string;
      title?: string;
      status?: string;
    }
    function query(q: { active: boolean; currentWindow: boolean }): Promise<Tab[]>;
    function create(of: { url: string; index: number; openerTabId: number }): Promise<Tab>;
    function sendMessage<T>(tabId: number, message: unknown, to: { documentId: string } | { frameId: number }): Promise<T>;
  }
  namespace scripting {
    /** `documentIds` are pages as they were loaded, so another page in the same tab is not meant. */
    type Target = { tabId: number; documentIds?: string[] };
    function executeScript<T>(of: { target: Target; func: () => T; injectImmediately?: boolean }): Promise<{ result?: T; documentId: string }[]>;
    function executeScript(of: { target: Target; files: string[]; injectImmediately?: boolean }): Promise<unknown>;
    function registerContentScripts(scripts: { id: string; matches: string[]; js: string[] }[]): Promise<void>;
    function unregisterContentScripts(of: { ids: string[] }): Promise<void>;
    function getRegisteredContentScripts(of: { ids: string[] }): Promise<unknown[]>;
    function insertCSS(of: { target: Target; files: string[] }): Promise<void>;
  }
  namespace storage {
    interface Area {
      /** Null gets everything. */
      get(key: string | null): Promise<Record<string, unknown>>;
      set(items: Record<string, unknown>): Promise<void>;
      remove(keys: string | string[]): Promise<void>;
      setAccessLevel(of: { accessLevel: 'TRUSTED_CONTEXTS' }): Promise<void>;
    }
    const local: Area;
    /** In memory, until the browser closes. */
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
    interface Sender {
      origin?: string;
      url?: string;
      documentId?: string;
      tab?: tabs.Tab;
    }
    const id: string;
    function sendMessage<T>(message: unknown): Promise<T>;
    function getManifest(): { version: string };
    function openOptionsPage(): Promise<void>;
    const onMessage: Event<(message: unknown, sender: Sender, reply: (answer: unknown) => void) => boolean | undefined>;
    function getURL(path: string): string;
    function getContexts(of: { contextTypes: 'OFFSCREEN_DOCUMENT'[] }): Promise<unknown[]>;
    const onStartup: Event<() => void>;
    const onInstalled: Event<(details: { reason: string }) => void>;
  }
  namespace commands {
    const onCommand: Event<(command: string, tab: tabs.Tab) => void>;
  }
  namespace action {
    function openPopup(): Promise<void>;
    function setBadgeText(of: { tabId: number; text: string }): Promise<void>;
  }
}
