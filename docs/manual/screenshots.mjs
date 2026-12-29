// Takes the screenshots of the manual in the real app window.
// Needs a test build that listens on port 9333 and playwright-core; see README.md here.
// Usage: node screenshots.mjs <folder with test.exe, demo/ and small.gpkg> <images folder> [part ...]
import { chromium } from 'playwright-core';
import { spawn } from 'node:child_process';
import fs from 'node:fs';
const [folder, out, ...wanted] = process.argv.slice(2), D = folder + '/';
const wait = (ms) => new Promise((r) => setTimeout(r, ms)), want = (part) => !wanted.length || wanted.includes(part);
const app = spawn(D + 'test.exe', { env: { ...process.env, WEBVIEW2_USER_DATA_FOLDER: D + 'profile' } });
let b, bad = 0;
for (let i = 0; i < 40 && !b; i++) { await wait(300); b = await chromium.connectOverCDP('http://127.0.0.1:9333').catch(() => null); }
const p = b.contexts()[0].pages()[0], cdp = await b.contexts()[0].newCDPSession(p);
p.setDefaultTimeout(20000); p.on('pageerror', (e) => console.log('PAGEERROR', e.message));
const size = async (height = 860) => { await cdp.send('Emulation.setDeviceMetricsOverride', { width: 1360, height, deviceScaleFactor: 1.5, mobile: false }); await wait(500); };
const left = p.locator('aside.left'), right = p.locator('aside.right'), card = (i) => left.getByRole('group', { name: 'Criterion ' + i });
const part = (title) => p.locator('aside section', { has: p.getByRole('heading', { name: title, exact: true }) }).first();
const save = async (name, clip) => { await p.screenshot({ path: `${out}/${name}.png`, clip }); console.log(name); };
/** One part of the window, or from one part to another. */
const piece = async (name, a, z = a) => {
  await a.scrollIntoViewIfNeeded(); await wait(300);
  const [s, e] = [await a.boundingBox(), await z.boundingBox()], x = Math.min(s.x, e.x) - 8, y = Math.max(0, s.y - 8);
  await save(name, { x, y, width: Math.max(s.x + s.width, e.x + e.width) + 8 - x, height: e.y + e.height + 8 - y });
};
/** Answers of file dialogs, in order. */
const answer = (...x) => p.evaluate((x) => {
  window.answers = x;
  if (window.faked) return;
  window.faked = true; const real = window.fetch;
  window.fetch = (u, o) => decodeURIComponent(String(u?.url ?? u)).includes('plugin:dialog')
    ? Promise.resolve(new Response(JSON.stringify(window.answers.shift() ?? null), { status: 200, headers: { 'Tauri-Response': 'ok', 'content-type': 'application/json' } })) : real(u, o);
}, x);
const home = async (streets = 'off') => {
  await p.evaluate((s) => { localStorage.setItem('streets', s); localStorage.setItem('theme', 'light'); localStorage.setItem('recent', '[]'); }, streets);
  await p.reload(); await size(); await p.getByRole('button', { name: 'Zones demo…' }).waitFor(); await wait(400);
};
const demo = async (name, file, areas) => {
  fs.rmSync(D + file, { force: true }); await answer(D + file); await p.getByRole('button', { name }).click();
  await p.getByText(areas + ' areas').first().waitFor({ timeout: 60000 }); await wait(3500); await p.getByRole('button', { name: 'Dismiss' }).click();
};
const go = async () => {
  const button = left.locator('.run button.primary'); await button.click(); await left.locator('.run progress').waitFor({ timeout: 3000 }).catch(() => {});
  await button.waitFor({ timeout: 90000 }); await wait(2500);
};
const pickFile = async (dialog, file) => { await answer(file); await dialog.getByRole('button', { name: /Choose/ }).first().click(); await wait(1200); };
const top = (element) => element.evaluate((e) => e.scrollTo(0, 0));
try {
  await p.getByRole('button', { name: 'Zones demo…' }).waitFor(); await wait(800);
  await home(); const modal = p.locator('dialog');
  if (want('start')) {
    await piece('welcome', p.locator('main.welcome .card'));
    await p.getByRole('button', { name: 'New project…' }).click(); await pickFile(modal, D + 'demo/UK_Districts/UK_Districts.shp');
    await modal.locator('select').first().selectOption('CODE'); await modal.getByRole('button', { name: 'Choose all' }).click(); await piece('new-project', modal);
    await modal.getByRole('button', { name: 'Cancel' }).click();
  }
  if (want('zones')) {
    await home(); await demo('Zones demo…', 'England.gpkg', '33,755');
    await p.getByRole('button', { name: 'Add table…' }).click(); await pickFile(modal, D + 'extra.xlsx'); await modal.getByLabel('Sheet of the workbook').selectOption('Vacancies'); await wait(1200); await piece('add-table', modal); await modal.getByRole('button', { name: 'Cancel' }).click();
    await left.getByLabel('Link islands to their nearest neighbour').check(); await wait(1500);
    await size(1500); await piece('neighbours', part('Neighbours')); await size();
    await card(1).locator('select').nth(1).selectOption('POP_TOTAL'); await left.getByLabel(/^Number of zones/).fill('300');
    await size(2400); await piece('goal-equal', part('Goals')); await left.locator('summary', { hasText: 'More settings' }).click(); await piece('zones-settings', part('Zones')); await size();
    await go(); await top(right); await top(left.locator('.by-hand')); await save('design-equal');
    await p.evaluate(() => {
      const mark = (n, el, dx = 0.5, dy = 0) => { const r = document.querySelector(el).getBoundingClientRect(), box = document.createElement('div'); box.className = 'mark';
        box.style.cssText = `position:fixed;z-index:99;left:${r.x + 2}px;top:${r.y + 2}px;width:${r.width - 4}px;height:${r.height - 4}px;border:3px solid #c00000;box-sizing:border-box;pointer-events:none`;
        const dot = document.createElement('div'); dot.textContent = n; dot.style.cssText = `position:absolute;left:${dx * 100}%;top:${dy * 100}%;transform:translate(-50%,6px);width:34px;height:34px;border-radius:50%;background:#c00000;color:#fff;font:bold 20px/34px sans-serif;text-align:center`;
        box.append(dot); document.body.append(box); };
      mark(1, 'header', 0.45, -0.05); mark(2, 'aside.left', 0.85, 0.02); mark(3, 'aside.left .run', 0.9, 0.1); mark(4, 'main', 0.5, 0.05); mark(5, 'aside.right', 0.9, 0.12);
    });
    await save('window'); await p.evaluate(() => document.querySelectorAll('.mark').forEach((m) => m.remove()));
    await left.getByRole('button', { name: 'Add criterion' }).click(); await card(2).locator('select').first().selectOption('similar-values');
    await card(2).locator('select').nth(1).selectOption('DISABLED'); await card(2).locator('select').nth(2).selectOption('POP_TOTAL');
    await size(2400); await piece('goals-mixed', part('Goals')); await size(); await go(); await top(right); await piece('results-mixed', right.locator('.top'));
    await right.getByRole('button', { name: 'Export…' }).click(); await piece('export-zoning', modal); await modal.getByRole('button', { name: 'Cancel' }).click();
    // The number of zones, on similar values alone.
    await card(1).getByRole('button', { name: /Remove/ }).click(); await left.getByLabel('Find it for me').check(); await go(); await size(2400); await piece('curve', part('Zones')); await size();
  }
  if (want('small')) {
    await p.evaluate((x) => localStorage.setItem('recent', JSON.stringify([x])), D + 'small.gpkg'); await p.reload(); await size(); await wait(800);
    await p.getByRole('button', { name: 'small.gpkg' }).click(); await p.getByText('25 areas').first().waitFor(); await wait(2500);
    await left.getByRole('button', { name: 'Edit links on the map' }).click(); await wait(800);
    const box = await p.locator('.map').boundingBox(), click = async (x, y) => { await p.mouse.move(box.x + box.width * x, box.y + box.height * y); await p.mouse.click(box.x + box.width * x, box.y + box.height * y); await wait(700); };
    await click(0.48, 0.22); await click(0.42, 0.68); await wait(800); await part('Neighbours').scrollIntoViewIfNeeded(); await save('links'); await left.getByRole('button', { name: 'Undo last change' }).click(); await left.getByRole('button', { name: 'Finish editing' }).click(); await wait(500);
    await card(1).locator('select').first().selectOption('similar-values').catch(async () => left.getByLabel('Zones should have').selectOption('similar-values'));
    await left.getByLabel(/^Field/).first().selectOption('DISABLED'); await left.getByLabel('Divide by').first().selectOption('POP_TOTAL'); await left.getByLabel(/^Number of zones/).fill('4');
    const s = part('Every possible zoning'), choose = (label, v, i = 0) => s.getByLabel(label).nth(i).selectOption(v);
    await choose(/^Compare/, 'DISABLED'); await choose('Divide by', 'POP_TOTAL'); await choose(/^with/, 'N_EMP'); await choose('Divide by', 'POP_TOTAL', 1); await choose('Check zone sizes by', 'POP_TOTAL');
    await s.getByLabel(/^Also every/).fill('7'); await s.getByRole('button', { name: 'Count them' }).click(); await s.getByText(/^4 zones: /).waitFor(); await wait(500);
    await size(2400); await piece('study-settings', s); await size();
    await s.getByRole('button', { name: 'Study them' }).click(); await right.locator('.study figure').first().waitFor({ timeout: 90000 }); await left.getByRole('button', { name: 'Cancel' }).waitFor({ state: 'detached', timeout: 90000 }); await wait(2500); await top(right); await save('study');
    await right.getByLabel('Show how certain borders are').check(); await right.getByText('Always a border').waitFor(); await wait(1500); await right.getByText('Always a border').scrollIntoViewIfNeeded(); await save('borders');
    await right.getByLabel('Show how certain borders are').uncheck(); await p.getByLabel('Street map').check(); await wait(6000); await save('streets'); await p.getByLabel('Street map').uncheck();
  }
  if (want('migration')) {
    await home(); await demo('Migration demo…', 'UK_migration.gpkg', '406'); await right.getByRole('heading', { name: 'Whole map' }).waitFor(); await wait(1500); await top(right); await save('migration');
    await p.getByRole('button', { name: 'Add migration flows…' }).click(); await pickFile(modal, D + 'demo/UK_Districts/Flows.csv'); await wait(2500);
    const lists = modal.locator('.three select'); await lists.nth(0).selectOption('origin').catch(() => {}); await wait(800); await lists.nth(1).selectOption('destination').catch(() => {}); await wait(800); await lists.nth(2).selectOption('MOVERS2010').catch(() => {}); await wait(2500);
    await piece('add-flows', modal); await modal.getByRole('button', { name: 'Cancel' }).click();
    const box = await p.locator('.map').boundingBox(); await p.mouse.move(box.x + box.width * 0.56, box.y + box.height * 0.62); await p.mouse.wheel(0, -500); await wait(1500); await p.mouse.click(box.x + box.width * 0.5, box.y + box.height * 0.55); await wait(1500); await save('migration-area');
    await right.getByRole('button', { name: 'Close' }).click(); await size(3000); await piece('migration-whole', part('Whole map'));
    await part('Distance model').getByRole('button', { name: 'Fit the model' }).click(); await right.getByText('Distance decay (beta)').waitFor(); await wait(400); await piece('distance-model', part('Distance model'));
    await part('Effect of the zones').getByLabel('From').fill('20'); await part('Effect of the zones').getByLabel('Step').fill('20'); await part('Effect of the zones').locator('input').nth(3).fill('50');
    await part('Effect of the zones').getByRole('button', { name: 'Compare zonings' }).click(); await part('Effect of the zones').locator('svg').waitFor({ timeout: 90000 }); await wait(800); await piece('scale-effects', part('Effect of the zones')); await size();
    // Zones that keep moves inside.
    await left.getByLabel('Zones should have').selectOption('moves-inside'); await left.getByLabel(/^Flows/).selectOption('2001'); await left.getByLabel('Link islands to their nearest neighbour').check(); await left.getByLabel(/^Number of zones/).fill('8');
    await size(2400); await piece('goal-moves', part('Goals')); await size(); await go(); await p.mouse.move(box.x + box.width * 0.5, box.y + box.height * 0.5); await p.mouse.wheel(0, 700); await wait(1500); await top(right); await save('moves-inside');
    await right.getByRole('button', { name: 'Migration', exact: true }).click(); await wait(2500); await top(right); await save('migration-zones');
    await p.getByRole('button', { name: 'Export project…' }).click(); await modal.getByLabel(/^Lite/).check(); await modal.getByLabel(/^Totals/).check(); await wait(500); await piece('export-project', modal); await modal.getByRole('button', { name: 'Cancel' }).click();
  }
  // A real conversation, with the model that is loaded in LM Studio. It makes a project in Documents/ZDS Studio.
  if (want('assistant')) {
    await home(); await p.evaluate((model) => window.__TAURI_INTERNALS__.invoke('save_assistant', { model: { provider: 'lm-studio', address: '', model }, key: null }), process.env.MODEL);
    await p.reload(); await size(); await p.getByRole('button', { name: 'Ask the assistant…' }).click(); await wait(800);
    await left.getByRole('button', { name: 'Change' }).click(); await wait(1500); await piece('assistant-settings', modal); await modal.getByRole('button', { name: 'Cancel' }).click();
    await left.getByLabel('Task topic').selectOption('rare-cases'); await wait(400); await piece('task-topic', left.locator('.write')); await left.getByLabel('Task topic').selectOption('');
    // The folder has the name of whoever takes the pictures.
    const plain = () => p.evaluate(() => { const walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT); for (let n; (n = walk.nextNode());) n.data = n.data.replace(/C:\\Users\\[^\\]+/g, 'C:\\Users\\you'); });
    const say = async (text, name) => {
      const began = Date.now(), load = left.getByRole('button', { name: 'Download', exact: true });
      await left.getByLabel('Your message').fill(text); await left.getByLabel('Your message').press('Enter'); await wait(800);
      while (await left.getByRole('button', { name: 'Stop' }).count()) {
        if (Date.now() - began > 200000) throw new Error('the assistant takes too long');
        if (await load.count()) { await wait(500); await plain(); if (name) await piece(name, left); await load.click(); }
        await wait(400);
      }
      await wait(2500); console.log((await left.locator('.list').innerText()).slice(-500));
    };
    await say('Group small areas in Leeds into 12 zones with about the same population', 'assistant-offer');
    for (let i = 0; i < 2 && !(await right.count()); i++) await say('Yes, please go on');
    await right.waitFor(); await wait(1500); await plain(); await top(right); await save('assistant');
    await say('Which census variables can I add?'); const census = left.locator('.census').last();
    await census.getByLabel('Find a topic').fill('tenure'); await census.locator('.topics summary').first().click(); await census.locator('.topics label').first().waitFor();
    await census.locator('.topics label').first().click(); await census.locator('.topics label').filter({ hasText: 'Social rented' }).first().click(); await wait(500); await piece('census-list', census);
    await left.getByRole('button', { name: 'Design', exact: true }).click(); await left.getByRole('button', { name: 'Remove fields…' }).click(); await modal.locator('.check').first().waitFor(); await modal.locator('.check input:enabled').last().check(); await wait(300); await piece('remove-fields', modal); await modal.getByRole('button', { name: 'Cancel' }).click();
  }
} catch (e) { bad = 1; console.log('FAILED', e.message.slice(0, 700)); await p.screenshot({ path: D + 'fail.png' }).catch(() => {}); }
await b.close().catch(() => {}); app.kill(); process.exit(bad);
