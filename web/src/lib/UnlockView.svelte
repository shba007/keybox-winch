<script lang="ts">
  let {
    busy = false,
    error = "",
    onUnlock,
  }: {
    busy?: boolean;
    error?: string;
    onUnlock: (code: string) => void;
  } = $props();

  let digits = $state<string[]>(["", "", "", "", "", ""]);
  let inputs = $state<(HTMLInputElement | null)[]>([null, null, null, null, null, null]);

  const code = $derived(digits.join(""));

  function handleInput(index: number, event: Event) {
    const target = event.currentTarget as HTMLInputElement;
    const raw = target.value.replace(/\D/g, "");

    if (raw.length > 1) {
      const chars = raw.slice(0, 6).split("");
      for (let i = 0; i < 6; i++) digits[i] = chars[i] ?? "";
      inputs[Math.min(chars.length, 5)]?.focus();
      if (chars.length === 6) onUnlock(chars.join(""));
      return;
    }

    digits[index] = raw;
    if (raw && index < 5) inputs[index + 1]?.focus();
    if (digits.every((d) => d.length === 1)) onUnlock(digits.join(""));
  }

  function handleKeydown(index: number, event: KeyboardEvent) {
    if (event.key === "Backspace" && !digits[index] && index > 0) {
      digits[index - 1] = "";
      inputs[index - 1]?.focus();
    } else if (event.key === "Enter" && /^\d{6}$/.test(code) && !busy) {
      onUnlock(code);
    }
  }
</script>

<div class="w-full max-w-[340px] text-center">
  <div class="mx-auto grid h-16 w-16 place-items-center rounded-full border border-white/30 text-white shadow-[0_0_40px_-6px_rgba(255,255,255,0.35)]">
    <svg class="h-6 w-6" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round">
      <rect x="5" y="11" width="14" height="9" rx="2" />
      <path d="M8 11V8a4 4 0 0 1 8 0v3" />
    </svg>
  </div>
  <h1 class="mt-6 text-[11px] font-medium tracking-[0.42em] text-white/60">KEYBOX WINCH</h1>
  <p class="mt-2 text-xs text-white/30">Enter your 6-digit code</p>

  <form onsubmit={(e) => e.preventDefault()} class="mt-10">
    <div class="flex justify-center gap-3">
      {#each digits as digit, i (i)}
        <input
          bind:this={inputs[i]}
          type="text"
          inputmode="numeric"
          autocomplete="one-time-code"
          maxlength="6"
          aria-label={`Digit ${i + 1}`}
          value={digit}
          disabled={busy}
          oninput={(e) => handleInput(i, e)}
          onkeydown={(e) => handleKeydown(i, e)}
          class="h-14 w-10 border-b bg-transparent text-center font-mono text-2xl font-light text-white outline-none transition-all disabled:opacity-40 {digit
            ? 'border-white shadow-[0_8px_16px_-10px_rgba(255,255,255,0.7)]'
            : 'border-white/20 focus:border-white'}"
        />
      {/each}
    </div>
    <div class="mt-6 h-5 text-xs tracking-wide text-white/70">
      {#if busy}<span class="text-white/40">Verifying…</span>{:else}{error}{/if}
    </div>
  </form>
</div>
