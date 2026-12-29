<script lang="ts">
  export type IconName =
    | 'inbox' | 'later' | 'archive' | 'feed' | 'highlights' | 'search' | 'settings'
    | 'plus' | 'check' | 'more' | 'close' | 'checks' | 'back' | 'next' | 'note' | 'copy' | 'trash' | 'up' | 'down' | 'unseen' | 'open' | 'tag'
    | 'offline' | 'text' | 'list' | 'contents' | 'pages' | 'file' | 'mail' | 'download' | 'select' | 'filter';

  let { name, size = 22 }: { name: IconName; size?: number } = $props();

  const paths: Record<IconName, string> = {
    select: 'M18 12v7H4V5h10M8 11l3 3 9-10',
    filter: 'M3 5h18M6 12h12M9 19h6',
    download: 'M12 3v12m-5-5 5 5 5-5M4 15v5h16v-5',
    inbox: 'M3.5 13.5 6.2 5.5h11.6l2.7 8M3.5 13.5V19h17v-5.5M3.5 13.5h5l1 2.2h5l1-2.2h5',
    later: 'M12 20.5a8.5 8.5 0 1 0 0-17 8.5 8.5 0 0 0 0 17ZM12 7.5V12l3 2',
    archive: 'M3.5 5h17v4h-17ZM5 9v10h14V9M9.5 13h5',
    feed: 'M5 5.5a13.5 13.5 0 0 1 13.5 13.5M5 11a8 8 0 0 1 8 8M6 18.2h.01',
    highlights: 'm14.5 4.5 5 5-8 8H6.5v-5ZM6.5 20.5h11',
    search: 'M10.5 17a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13ZM15.5 15.5l5 5',
    settings: 'M4 7h9M17 7h3M4 17h3M11 17h9M15 4.5v5M9 14.5v5',
    plus: 'M12 5v14M5 12h14',
    check: 'm5 12.5 4.5 4.5L19 7.5',
    more: 'M4.7 12a.8.8 0 1 0 1.6 0 .8.8 0 1 0-1.6 0ZM11.2 12a.8.8 0 1 0 1.6 0 .8.8 0 1 0-1.6 0ZM17.7 12a.8.8 0 1 0 1.6 0 .8.8 0 1 0-1.6 0Z',
    close: 'm6 6 12 12M18 6 6 18',
    back: 'm14.5 5-7 7 7 7',
    checks: 'm2.5 12.5 4.5 4.5 8.5-9.5M12 17l9.5-9.5',
    next: 'm9.5 5 7 7-7 7',
    note: 'M5 4.5h14v11H12l-4 4v-4H5ZM8.5 9h7M8.5 12h4',
    copy: 'M8.5 8.5h11v11h-11ZM15.5 8.5v-4h-11v11h4',
    trash: 'M5 7h14M9.5 7V4.5h5V7M7 7l.8 12.5h8.4L17 7M10.5 10.5v6M13.5 10.5v6',
    up: 'm6 14.5 6-6 6 6',
    down: 'm6 9.5 6 6 6-6',
    unseen: 'M12 16.5a4.5 4.5 0 1 0 0-9 4.5 4.5 0 0 0 0 9Z',
    open: 'M13.5 4.5h6v6M19.5 4.5l-8 8M17 14v5.5H4.5V7H10',
    offline: 'M4 4l16 16M7.5 9.2A4.5 4.5 0 0 0 8 18h8.8M10 6.8A5.5 5.5 0 0 1 17 11a3.8 3.8 0 0 1 2.8 5.2',
    text: 'M3 18.5 8 5.5l5 13M4.7 14h6.6M20.5 18.5v-7M20.5 15a3 3.5 0 1 1-6 0 3 3.5 0 0 1 6 0Z',
    list: 'M3.5 5h17v14h-17ZM9.5 5v14',
    contents: 'M9 6.5h11M9 12h11M9 17.5h11M4.5 6.5h.01M4.5 12h.01M4.5 17.5h.01',
    pages: 'M8 3.5h11.5v14H8ZM8 7H4.5v13.5H16v-3M11 7.5h5.5M11 10.5h5.5M11 13.5h3',
    file: 'M6 3.5h8l4.5 4.5v12.5H6ZM13.5 3.5v5h5',
    mail: 'M3.5 6h17v12.5h-17ZM4 6.5l8 6.5 8-6.5',
    tag: 'M4.5 12.2V4.5h7.7l7.3 7.3-7.7 7.7ZM8.5 8.5h.01',
  };
</script>

<svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" focusable="false">
  <path d={paths[name]} />
</svg>
