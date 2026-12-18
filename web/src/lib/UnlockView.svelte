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
  const isComplete = $derived(code.length === 6 && /^\d{6}$/.test(code));

  function handleInput(index: number, event: Event) {
    const target = event.currentTarget as HTMLInputElement;
    const raw = target.value.replace(/\D/g, "");

    if (raw.length > 1) {
      const chars = raw.slice(0, 6).split("");
      for (let i = 0; i < 6; i++) {
        digits[i] = chars[i] ?? "";
      }
      const nextIdx = Math.min(chars.length, 5);
      inputs[nextIdx]?.focus();
      if (chars.length === 6) {
        onUnlock(chars.join(""));
      }
      return;
    }

    digits[index] = raw;
    if (raw && index < 5) {
      inputs[index + 1]?.focus();
    }
    if (digits.every((d) => d.length === 1)) {
      onUnlock(digits.join(""));
    }
  }

  function handleKeydown(index: number, event: KeyboardEvent) {
    if (event.key === "Backspace" && !digits[index] && index > 0) {
      digits[index - 1] = "";
      inputs[index - 1]?.focus();
    } else if (event.key === "Enter" && isComplete && !busy) {
      onUnlock(code);
    }
  }

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (isComplete && !busy) {
      onUnlock(code);
    }
  }
</script>

<div class="w-full max-w-sm rounded-xl border border-[#e9e9e7] bg-[#ffffff] p-6 shadow-[0_1px_3px_rgba(0,0,0,0.04)] sm:p-7">
  <div class="mb-6 flex items-center justify-between">
    <div class="flex items-center gap-2.5">
      <div class="flex h-8 w-8 items-center justify-center rounded-lg border border-[#e9e9e7] bg-[#f7f6f3] text-[#37352f]">
        <svg class="h-4 w-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
          <circle cx="7.5" cy="15.5" r="4.5" />
          <path d="m21 2-9.6 9.6" />
          <path d="m15.5 7.5 3 3L22 7l-3-3" />
        </svg>
      </div>
      <div>
        <h1 class="text-base font-semibold tracking-tight text-[#37352f]">Keybox Winch</h1>
        <p class="text-xs text-[#787774]">Enter 6-digit access code</p>
      </div>
    </div>
    <span class="rounded-full bg-[#f1f1ef] px-2.5 py-0.5 text-[11px] font-medium text-[#787774]">
      Locked
    </span>
  </div>

  <form onsubmit={submit} class="space-y-5">
    <div class="grid grid-cols-6 gap-2">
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
          class="h-12 w-full rounded-lg border border-[#e9e9e7] bg-[#f7f6f3] text-center font-mono text-lg font-semibold text-[#37352f] transition-colors outline-none focus:border-[#2383e2] focus:bg-[#ffffff] disabled:opacity-50"
        />
      {/each}
    </div>

    {#if error}
      <div class="rounded-lg bg-[#fdebec] px-3 py-2 text-xs font-medium text-[#e03e3e]">
        {error}
      </div>
    {/if}

    <button
      type="submit"
      disabled={!isComplete || busy}
      class="w-full rounded-lg bg-[#37352f] px-4 py-2.5 text-sm font-medium text-[#ffffff] transition-opacity hover:opacity-90 disabled:cursor-not-allowed disabled:opacity-40"
    >
      {busy ? "Verifying…" : "Unlock"}
    </button>
  </form>
</div>
