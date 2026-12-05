<script lang="ts">
  import { t } from '../i18n/index.svelte';
  import { ui } from '../stores/ui.svelte';
  import Modal from './Modal.svelte';
</script>

{#if ui.confirmRequest}
  {@const request = ui.confirmRequest}
  <Modal
    label={request.title}
    role="alertdialog"
    describedby="confirm-body"
    onclose={() => {
      ui.answer(false);
    }}
  >
    <div class="flex flex-col gap-2 p-5">
      <h2 class="text-base font-semibold">{request.title}</h2>
      <p id="confirm-body" class="text-sm text-ink-muted">{request.body}</p>
    </div>
    <div class="flex justify-end gap-2 border-t border-line bg-surface-2/50 px-5 py-3">
      <!-- En una acción destructiva el foco empieza en «Cancelar»: Intro no borra nada. -->
      <button
        type="button"
        data-autofocus={request.danger ? true : undefined}
        class="pf-btn pf-btn-ghost"
        onclick={() => {
          ui.answer(false);
        }}>{t('actions.cancel')}</button
      >
      <button
        type="button"
        data-autofocus={request.danger ? undefined : true}
        class="pf-btn {request.danger ? 'pf-btn-danger' : 'pf-btn-primary'}"
        onclick={() => {
          ui.answer(true);
        }}>{request.confirmLabel}</button
      >
    </div>
  </Modal>
{/if}
