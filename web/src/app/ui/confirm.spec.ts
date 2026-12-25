import { TestBed } from '@angular/core/testing';
import { ConfirmHost, ConfirmService } from './confirm';

describe('ConfirmService', () => {
  async function ask() {
    const fixture = TestBed.createComponent(ConfirmHost);
    const answer = TestBed.inject(ConfirmService).ask({
      title: 'Hapus website?',
      message: 'Semua scan ikut terhapus.',
      confirmLabel: 'Hapus',
      danger: true,
    });
    await fixture.whenStable();
    const el = fixture.nativeElement as HTMLElement;
    const press = async (text: string) => {
      [...el.querySelectorAll('button')].find((b) => (b.textContent!.trim() || b.ariaLabel) === text)!.click();
      await fixture.whenStable();
    };
    return { el, answer, press, fixture };
  }

  it('answers yes only for the confirm button', async () => {
    const yes = await ask();
    expect(yes.el.textContent).toContain('Semua scan ikut terhapus.');
    await yes.press('Hapus');
    expect([await yes.answer, yes.el.querySelector('dialog')]).toEqual([true, null]);
  });

  it('answers no for cancel, the close button and Escape', async () => {
    for (const how of ['Batal', 'Tutup', 'Escape']) {
      const no = await ask();
      if (how === 'Escape') no.el.querySelector('dialog')!.dispatchEvent(new Event('cancel', { cancelable: true }));
      else await no.press(how);
      expect(await no.answer).toBe(false);
      await no.fixture.whenStable();
      expect(no.el.querySelector('dialog')).toBeNull();
      TestBed.resetTestingModule();
    }
  });

  it('answers no to a question replaced by a newer one', async () => {
    const first = await ask();
    TestBed.inject(ConfirmService).ask({ title: 'Lain', message: '', confirmLabel: 'Ya' });
    expect(await first.answer).toBe(false);
  });
});
