<script lang="ts">
  import { onMount } from 'svelte';
  import type { ApiFailure } from '../api/client.ts';
  import { join, login, setup } from '../app/session.svelte.ts';
  import { LOCKOUT_MINUTES, newPasswordProblem, PASSWORD_MAX, PASSWORD_MIN } from '../lib/limits.ts';
  import Brand from './Brand.svelte';

  let { mode, code = '', inline = false }: { mode: 'login' | 'setup' | 'join'; code?: string; inline?: boolean } = $props();

  let username = $state('');
  let password = $state('');
  let token = $state('');
  // svelte-ignore state_referenced_locally
  let invite = $state(code);
  let busy = $state(false);
  let problem = $state('');

  let box = $state<HTMLElement>();
  /** Someone whose session ended has to sign in, so the dialog opens again if the browser closes it. */
  const hold = () => void (inline && (box as HTMLDialogElement).showModal());
  onMount(hold);

  const copy = {
    login: { title: 'Sign in', action: 'Sign in', lead: '' },
    setup: { title: 'Set up Doppio', action: 'Create the first account', lead: 'This account will be the admin. The setup token is printed in the server log when it first starts.' },
    join: { title: 'Join your household', action: 'Create account', lead: 'Someone invited you. Choose a username and a password.' },
  } as const;

  function say(f: ApiFailure): string {
    if (f.status === 'network') return 'Cannot reach the server. Check your connection and try again.';
    if (f.status === 429) return `Too many attempts. Wait ${LOCKOUT_MINUTES} minutes and try again.`;
    if (mode === 'login' && f.status === 401) return 'That username and password do not match.';
    return f.message;
  }

  async function submit(e: SubmitEvent) {
    e.preventDefault();
    if (busy) return;
    problem = mode === 'login' ? '' : newPasswordProblem(password);
    if (problem) return;
    busy = true;
    const failure =
      mode === 'login' ? await login(username, password) : mode === 'setup' ? await setup(token, username, password) : await join(invite, username, password);
    if (failure) problem = say(failure);
    busy = false;
  }
</script>

<svelte:element this={inline ? 'dialog' : 'main'} bind:this={box} class={["auth", inline && "inline"]} aria-labelledby={inline ? 'auth-title' : undefined} onclose={hold} oncancel={(e: Event) => e.preventDefault()}>
  <form onsubmit={submit} aria-labelledby="auth-title">
    {#if !inline}
      <div class="mark"><Brand size={44} /></div>
    {/if}
    <h1 id="auth-title">{inline ? 'Your session ended' : copy[mode].title}</h1>
    {#if inline}
      <p class="hint">Sign in again to keep going. Nothing you did is lost.</p>
    {:else if copy[mode].lead}
      <p class="hint">{copy[mode].lead}</p>
    {/if}

    {#if mode === 'setup'}
      <label class="field"><span>Setup token</span><input class="input" bind:value={token} required autocomplete="off" autocapitalize="off" spellcheck="false" /></label>
    {/if}
    {#if mode === 'join'}
      <label class="field"><span>Invite code</span><input class="input" bind:value={invite} required autocomplete="off" autocapitalize="off" spellcheck="false" /></label>
    {/if}
    <label class="field"><span>Username</span><input class="input" bind:value={username} required autocomplete="username" autocapitalize="off" spellcheck="false" /></label>
    <label class="field"><span>Password</span><input class="input" type="password" bind:value={password} required minlength={mode === 'login' ? undefined : PASSWORD_MIN} autocomplete={mode === 'login' ? 'current-password' : 'new-password'} /></label>
    {#if mode !== 'login'}<p class="hint">{PASSWORD_MIN} to {PASSWORD_MAX} characters.</p>{/if}

    {#if problem}<p class="problem" role="alert">{problem}</p>{/if}
    <button class="btn primary" type="submit" disabled={busy}>{busy ? 'Working' : copy[mode].action}</button>

    {#if !inline}
      <p class="alt">
        {#if mode === 'login'}Have an invite code? <a href="#/join">Join with it</a>.{:else if mode === 'join'}Already have an account? <a href="#/login">Sign in</a>.{/if}
      </p>
    {/if}
  </form>
</svelte:element>

<style>
  .auth { min-height: 100dvh; display: grid; place-items: center; padding: 1.5rem 1.2rem calc(1.5rem + var(--safe-b)); }
  .auth.inline { inset: 0; width: 100%; max-width: none; height: 100dvh; max-height: none; border: 0; color: inherit; background: var(--scrim); backdrop-filter: blur(2px); }
  .auth.inline::backdrop { background: none; }
  form { width: min(24rem, 100%); display: grid; gap: 1rem; }
  .inline form { background: var(--surface); padding: 1.5rem; border-radius: 0.8rem; border: 1px solid var(--rule); }
  .mark { color: var(--enamel); }
  h1 { font-size: 1.7rem; font-weight: 700; letter-spacing: -0.02em; line-height: 1.15; }
  .alt { color: var(--steel); font-size: 0.95rem; }
  .alt a { color: var(--ink); }
</style>
