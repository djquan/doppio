const midnight = (days = 0) => {
  const d = new Date();
  return new Date(d.getFullYear(), d.getMonth(), d.getDate() + days).getTime();
};

/** When the day began on this device. It moves on in a page that stays open overnight. */
export function today(): { readonly start: number } {
  let start = $state(midnight());
  $effect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const look = () => {
      start = midnight();
      clearTimeout(timer);
      timer = setTimeout(look, midnight(1) - Date.now());
    };
    look();
    document.addEventListener('visibilitychange', look);
    return () => {
      clearTimeout(timer);
      document.removeEventListener('visibilitychange', look);
    };
  });
  return {
    get start() {
      return start;
    },
  };
}
