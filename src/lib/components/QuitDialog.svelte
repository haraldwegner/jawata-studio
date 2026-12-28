<script lang="ts">
  /** The quit dialog with three exits: its buttons, the progress line of a compaction and a failed run's last line. */
  export let labels: string[] = [];
  export let progress = "";
  export let failure = "";
  export let onChoose: (label: string) => void = () => {};
</script>

{#if labels.length > 0}
  <div class="quit-dialog" role="dialog" aria-modal="true">
    <p>{failure || progress || "Quit jawata-studio?"}</p>
    <div class="quit-dialog-actions">
      {#each labels as label}
        <button type="button" on:click={() => onChoose(label)}>{label}</button>
      {/each}
    </div>
  </div>
{/if}
