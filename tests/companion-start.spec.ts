import {expect, test, type Page} from '@playwright/test';
import {once} from 'node:events';
import {rm, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {fixtureNotebook} from './fixture';
import type {Row} from '../src/api';

async function openCompanion(page: Page, rpc: (op: string, args: Row) => Promise<unknown>, path = '/#activity') {
  await page.exposeFunction('companionRpc', rpc);
  await page.addInitScript(() => {
    (window as any).__TAURI_EVENT_PLUGIN_INTERNALS__ = {unregisterListener() {}};
    (window as any).__TAURI_INTERNALS__ = {
      transformCallback: () => 1, unregisterCallback() {},
      invoke: (command: string, payload: Row) => command === 'notebook'
        ? (window as any).companionRpc(payload.operation, payload.args)
        : Promise.resolve(1),
    };
  });
  await page.setViewportSize({width: 420, height: 430});
  await page.goto(path);
}

async function closeNotebook(book: Awaited<ReturnType<typeof fixtureNotebook>>) {
  const closed = once(book.core, 'close');
  book.core.stdin.end();
  await closed;
  await rm(book.folder, {recursive: true, force: true});
}

const nativeWindow = new Set(['activitySize', 'activityIntent', 'activityAnchor', 'takeSelection']);

test('slow permission reads still reveal the source controls', async ({page}) => {
  const book = await fixtureNotebook();
  const pending: Array<() => void> = [];
  let delaying = false;
  let settingsOpened = false;
  try {
    await book.rpc('mark', {points:[[0.2,0.3],[0.6,0.65]]});
    await book.rpc('finish');
    await book.rpc('activityConfigure', {scope:'selected'});
    await openCompanion(page, async (op, args) => {
      if (nativeWindow.has(op)) return null;
      if (op === 'activitySettings') {
        if (delaying) await new Promise<void>(resolve => pending.push(resolve));
        else settingsOpened = true;
      }
      return book.rpc(op, args);
    }, '/#settings');
    await expect.poll(() => settingsOpened).toBe(true);
    await page.clock.install();
    delaying = true;
    await page.getByText('Screen access, notes & folders', {exact:true}).click();
    await expect.poll(() => pending.length).toBeGreaterThan(0);
    await page.clock.runFor(6500);
    expect(pending.length).toBe(1);
    pending.shift()!();
    await expect(page.getByRole('checkbox', {name:'Messages', exact:true})).toBeVisible();
  } finally {
    delaying = false;
    for (const finish of pending) finish();
    await page.close();
    await closeNotebook(book);
  }
});

test('forgetting Notes and Mail removes their quotes from the current chat and keeps the rest after relaunch', async ({page}) => {
  let book = await fixtureNotebook();
  const menu = 'Peas and mint.';
  const arrival = 'Use the orchard entrance.';
  const keep = 'I will bring my blue pencil.';
  const nav = page.getByRole('navigation', {name: 'Beside menu'});
  const earlier = async () => {
    await page.getByRole('button', {name:'What Beside knows'}).click();
    await nav.getByRole('button', {name:'Sources'}).click();
    await page.getByText('Notes, Mail & folders', {exact:true}).click();
  };
  try {
    await book.rpc('companionSetup', {step:'ready'});
    await writeFile(join(book.folder,'apple-notes.json'), JSON.stringify([['n','Picnic','Menu: '+menu]]));
    await writeFile(join(book.folder,'example.mbox'), 'From robin@example.org Sat Jan  1 00:00:00 2025\nSubject: Arrival\nMessage-ID: <r@example.org>\n\n'+arrival+'\n');
    await openCompanion(page, (op,args) => nativeWindow.has(op) ? Promise.resolve(null) : book.rpc(op,args));
    await earlier();
    await page.getByRole('button', {name:'Import Apple Notes'}).click();
    await expect.poll(async () => (await book.rpc('activitySettings')).importedAppleNotes, {timeout:30_000}).toBe(1);
    await expect(page.getByRole('button', {name:'Remove imported notes'})).toBeEnabled();
    await page.getByRole('button', {name:'Import Mail export'}).click();
    await expect.poll(async () => (await book.rpc('activitySettings')).importedMail, {timeout:30_000}).toBe(1);
    await expect(page.getByRole('button', {name:'Remove imported messages'})).toBeEnabled();
    const epoch = await book.rpc('activityEpoch');
    const inputs: string[] = await book.rpc('fixtureRetrieval', {query:'Peas mint orchard entrance'});
    const noteId = inputs.find(id => id.startsWith('apple-note:'));
    const mailId = inputs.find(id => id.startsWith('apple-mail:'));
    expect(noteId && mailId).toBeTruthy();
    const paraphrase = 'The picnic starts with a green vegetable dish.';
    const id = 'b9159123-e1ed-4ea3-9e80-64d2562eb294';
    const chat = {id,title:'Picnic planning',updatedAt:123,epoch,turns:[
      {id:'own',question:'Picnic planning',answer:keep,sources:[],epoch},
      {id:'mixed',question:'What should guests know?',answer:paraphrase+' '+arrival,
        sources:[{id:mailId,title:'Arrival',quote:arrival}],sourceInputs:[noteId],brain:{mode:'local'},epoch},
      {id:'mail',question:'Which entrance?',answer:arrival,quote:arrival,quoteTitle:'Arrival',sources:[],workKind:'passage',epoch},
    ]};
    await page.evaluate(old => localStorage.setItem('beside.floating.chats',JSON.stringify([old])), chat);
    await page.reload();
    await page.getByRole('button', {name:'What Beside knows'}).click();
    await nav.getByRole('button', {name:'Chats'}).click();
    await page.getByRole('button', {name:'Import earlier chats'}).click();
    await page.getByRole('button', {name:/Picnic planning/}).click();
    const field = page.getByRole('textbox', {name:'Follow up'});
    await field.fill('Give me the exact line from that email');
    await field.press('Enter');
    await expect(page.locator('.activity-turn .reply').nth(3)).toHaveText(arrival);
    await field.fill('What was on the menu in my note “Picnic”?');
    await field.press('Enter');
    await expect(page.locator('.activity-turn .reply').nth(4)).toHaveText(menu);
    await expect.poll(async () => (await book.rpc('floatingChats'))[0].turns.length).toBe(5);
    await expect(page.locator('.activity-turn .reply').nth(1)).toContainText(paraphrase);
    await earlier();
    await page.getByRole('button',{name:'Remove imported notes'}).click();
    await expect(page.getByRole('button',{name:'Remove imported notes'})).toHaveCount(0);
    await nav.getByRole('button',{name:'Ask Beside'}).click();
    await expect(page.locator('.activity-turn')).toHaveCount(5);
    await expect(page.locator('.activity-turn .reply').last()).toHaveText('Quoted passage removed.');
    await expect(page.locator('main')).not.toContainText(menu);
    await expect(page.locator('main')).not.toContainText(paraphrase);
    await expect(page.locator('.activity-turn .reply').nth(1)).toHaveText(arrival);
    await expect(page.locator('.activity-turn .reply').nth(2)).toHaveText(arrival);
    await earlier();
    await page.getByRole('button',{name:'Remove imported messages'}).click();
    await expect(page.getByRole('button',{name:'Remove imported messages'})).toHaveCount(0);
    const closed = once(book.core,'close');
    book.core.stdin.end();
    await closed;
    book = await fixtureNotebook(false,undefined,book.folder);
    await page.reload();
    await page.getByRole('button',{name:'Chats', exact:true}).click();
    await page.getByRole('button',{name:/Picnic planning/}).click();
    await expect(page.locator('.activity-turn')).toHaveCount(5);
    await expect(page.locator('.activity-turn .reply').first()).toHaveText(keep);
    await expect(page.locator('main')).not.toContainText(arrival);
    await expect(page.locator('main')).not.toContainText(menu);
    await expect(page.locator('main')).not.toContainText(paraphrase);
    expect(await book.rpc('floatingChats')).toMatchObject([{id,title:'Picnic planning'}]);
  } finally { await closeNotebook(book); }
});

test('forgetting an imported answer also forgets Inkling’s rewording and keeps a new subject', async ({page}) => {
  test.skip(process.env.BESIDE_TEST_INKLING !== '1', 'Uses the installed local Inkling model.');
  test.setTimeout(240_000);
  const book = await fixtureNotebook();
  try {
    await book.rpc('companionSetup', {step:'ready'});
    await book.rpc('fixtureInkling');
    await writeFile(join(book.folder,'apple-notes.json'), JSON.stringify([
      ['dispatch','Courier instruction','Collect the enamel picture frames from the loading bay at 14:20.'],
    ]));
    await book.rpc('refreshAppleNotes');
    await openCompanion(page, (op,args) => nativeWindow.has(op) ? Promise.resolve(null) : book.rpc(op,args));
    async function ask(label: string, question: string, index: number, expected: RegExp) {
      const field = page.getByRole('textbox', {name:label});
      await field.fill(question);
      await field.press('Enter');
      await expect(page.locator('.activity-turn .reply').nth(index)).toContainText(expected, {timeout:90_000});
    }
    await ask('Your question', 'When should I collect the enamel frames? Give only the 24-hour time.', 0, /14:20/);
    await ask('Follow up', 'Spell that out in words, please.', 1, /fourteen|twenty|two twenty/i);
    await ask('Follow up', 'New subject. Compute nine plus seven. Give only the number.', 2, /16|sixteen/i);
    await page.getByRole('button', {name:'What Beside knows'}).click();
    const nav = page.getByRole('navigation', {name:'Beside menu'});
    await nav.getByRole('button', {name:'Sources'}).click();
    await page.getByText('Notes, Mail & folders', {exact:true}).click();
    await page.getByRole('button', {name:'Remove imported notes'}).click();
    await nav.getByRole('button', {name:'Ask Beside'}).click();
    const replies = page.locator('.activity-turn .reply');
    await expect(replies.nth(0)).toHaveText('Source passage removed.');
    await expect(replies.nth(1)).toHaveText('Source passage removed.');
    await expect(replies.nth(2)).toContainText(/16|sixteen/i);
    const [chat] = await book.rpc('floatingChats');
    expect(chat.turns.map((turn: Row) => turn.answer)).toEqual(await replies.allTextContents());
  } finally { await closeNotebook(book); }
});

test('forgetting a screen from its visible receipt keeps the other answer open', async ({page}) => {
  page.setDefaultTimeout(10000);
  const book = await fixtureNotebook();
  try {
    await book.rpc('companionSetup', {step:'ready'});
    await book.rpc('activityConfigure', {scope:'displays'});
    await book.rpc('activityConfigure', {enabled:true});
    await book.rpc('fixtureActivity', {source:'display',title:'Workshop rota',body:'Collect the prints from the east door.'});
    const {epoch,events} = await book.rpc('activityJournal');
    const id = '33af9bad-e254-4d38-8159-da6295cc99cb';
    await book.rpc('saveFloatingChat', {chats:[{id,title:'Workshop visit',updatedAt:123,epoch,turns:[
      {id:'independent',question:'Bring anything?',answer:'Bring a pencil.',sources:[],epoch},
      {id:'dependent',question:'Which door?',answer:events[0].snippet,sources:[{id:events[0].id,title:'Workshop rota'}],epoch},
    ]}]});
    await openCompanion(page, (op,args) => nativeWindow.has(op) ? Promise.resolve(null) : book.rpc(op,args));
    await page.getByRole('button',{name:'Chats',exact:true}).click();
    await page.getByRole('button',{name:/Workshop visit/}).click();
    await page.locator('.activity-turn').last().getByRole('button',{name:'Workshop rota'}).click();
    await page.getByRole('button',{name:'Open in Memory'}).click();
    await page.locator('.answer-evidence').getByRole('button',{name:'Forget',exact:true}).click();
    await page.getByRole('navigation',{name:'Beside menu'}).getByRole('button',{name:'Ask Beside'}).click();
    await expect(page.locator('.activity-turn .reply')).toHaveText(['Bring a pencil.','Source passage removed.']);
    expect((await book.rpc('floatingChats'))[0].id).toBe(id);
  } finally { await closeNotebook(book); }
});

test('an empty notebook can start quietly and keeps the decision after a relaunch', async ({page}, info) => {
  const book = await fixtureNotebook();
  const calls: string[] = [];
  try {
    await openCompanion(page, async (op, args) => {
      calls.push(op);
      return nativeWindow.has(op) ? null : book.rpc(op, args);
    });
    const setup = page.getByRole('region', {name: 'Set up Beside'});
    await expect(setup).toBeVisible();
    await expect(page.getByRole('button', {name: 'Choose a model file…'})).toBeVisible();
    await expect(page.getByRole('textbox', {name: 'Your question'})).toHaveCount(0);
    await expect(setup.getByText('Checking this Mac')).toHaveCount(0);
    await setup.screenshot({path: info.outputPath('first-launch.png')});
    await setup.getByRole('button', {name: 'Set up later'}).click();
    await expect(page.getByRole('textbox', {name: 'Your question'})).toBeFocused();
    expect((await book.rpc('state')).setup).toBe(true);
    expect((await book.rpc('activitySettings')).enabled).toBe(false);
    expect(calls).not.toContain('activityPermission');
    expect(calls).not.toContain('downloadBundled');
    await page.reload();
    await expect(page.getByRole('textbox', {name: 'Your question'})).toBeVisible();
    await expect(setup).toHaveCount(0);
  } finally { await closeNotebook(book); }
});

test('first launch lets users connect a cloud model from step 1 and continues to screen setup', async ({page}) => {
  const book = await fixtureNotebook();
  try {
    let connected = false;
    await openCompanion(page, async (op, args) => {
      if (nativeWindow.has(op)) return null;
      if (op === 'connectPlan') {
        await book.rpc('fixturePlanAccount');
        connected = true;
        return {connected: true};
      }
      return book.rpc(op, args);
    });
    const setup = page.getByRole('region', {name: 'Set up Beside'});
    await expect(setup).toBeVisible();
    await setup.getByRole('button', {name: 'Connect ChatGPT or cloud'}).click();
    await expect(page.getByRole('tab', {name: 'Cloud'})).toHaveAttribute('aria-selected', 'true');
    await page.getByRole('checkbox', {name: /Allow screen & memory context/}).check();
    await page.getByRole('button', {name: 'Sign in with ChatGPT'}).click();
    await expect.poll(() => connected).toBe(true);
    await expect(page.getByRole('heading', {name: 'Remember what you’ve seen?'})).toBeVisible();
    await page.getByRole('button', {name: 'Keep it off'}).click();
    await expect(page.getByRole('textbox', {name: 'Your question'})).toBeFocused();
  } finally { await closeNotebook(book); }
});

test('cloud-only setup offers a local model before requesting one-window access', async ({page}) => {
  const book=await fixtureNotebook();
  const calls:string[]=[];
  let installed=false;
  try {
    await book.rpc('companionSetup',{step:'screen'});
    await openCompanion(page,async(op,args)=>{
      calls.push(op);
      if(nativeWindow.has(op)) return null;
      if(op==='modelDownloadStatus') return {choices:[{label:'Local model',file:'local.gguf',fits:true,installedCopy:true}]};
      if(op==='useInstalledModel') { installed=true; return {name:'Local model'}; }
      const result=await book.rpc(op,args);
      return op==='activitySettings' ? {...result,brain:{mode:'cloud'},localModel:installed?{name:'Local model'}:null,screenPermission:false}:result;
    });
    await page.getByRole('button',{name:'Only when I ask',exact:true}).click();
    await expect(page.getByRole('heading',{name:'Read this window privately.'})).toBeVisible();
    expect(calls).not.toContain('activityPermission');
    await page.getByRole('button',{name:'Use Local model',exact:true}).click();
    await expect(page.getByRole('heading',{name:'Read only when you ask.'})).toBeVisible();
    await expect(page.getByRole('button',{name:'Allow Screen Recording'})).toBeVisible();
    expect(calls).not.toContain('activityPermission');
  } finally {await closeNotebook(book);}
});

test('a public topic can be clarified without a model, and a private follow-up stays local', async ({page}) => {
  const book = await fixtureNotebook();
  try {
    await book.rpc('companionSetup', {step: 'ready'});
    let last: Row = {};
    await openCompanion(page, async (op, args) => {
      if (nativeWindow.has(op)) return null;
      if (op === 'activityAsk') last = args;
      return book.rpc(op, args);
    });
    const field = page.getByRole('textbox', {name: /Your question|Follow up/});
    await field.fill('Look this up');
    await field.press('Enter');
    await expect(page.locator('.activity-turn .reply').last()).toContainText('What public topic');
    await field.fill('Remember that I prefer short replies.');
    await field.press('Enter');
    await expect.poll(() => last.awaitingSearchTopic).toBe(true);
    await expect(page.locator('.activity-turn .reply').last()).toContainText(/remember|saved|short replies/i);
    expect(last.publicQuery).toBeUndefined();
  } finally {
    await closeNotebook(book);
  }
});

test('screen memory waits for macOS and an explicit start, then works across reopen', async ({page}) => {
  const book = await fixtureNotebook();
  try {
    await book.rpc('companionSetup', {step: 'screen'});
    let allowed = false;
    const changes: Row[] = [];
    await openCompanion(page, async (op, args) => {
      if (nativeWindow.has(op)) return null;
      if (op === 'activityPermission') return false;
      if (op === 'activityConfigure') changes.push(args);
      const value = await book.rpc(op, args);
      return op === 'activitySettings' ? {...value, screenPermission: allowed} : value;
    });
    await page.getByRole('button', {name: 'Allow Screen Recording'}).click();
    await expect(page.getByRole('status')).toContainText('System Settings');
    expect(changes).toHaveLength(0);
    await page.reload();
    await expect(page.getByRole('button', {name: 'Allow Screen Recording'})).toBeVisible();
    allowed = true;
    await page.evaluate(() => window.dispatchEvent(new Event('focus')));
    const start = page.getByRole('button', {name: 'Turn on screen memory'});
    await expect(start).toBeVisible();
    expect((await book.rpc('activitySettings')).enabled).toBe(false);
    await start.click();
    await expect(page.getByRole('textbox', {name: 'Your question'})).toBeVisible();
    expect(changes).toEqual([{scope: 'displays'}, {enabled: true}]);
    expect((await book.rpc('activitySettings')).companionSetup).toBe('ready');
    await page.reload();
    await expect(page.getByRole('region', {name: 'Set up Beside'})).toHaveCount(0);
  } finally { await closeNotebook(book); }
});

test('first launch can use an already downloaded Inkling with a live readiness check', async ({page}) => {
  test.skip(process.env.BESIDE_TEST_INKLING !== '1', 'Needs a previously downloaded local Inkling.');
  const book = await fixtureNotebook();
  const calls: string[] = [];
  try {
    const choices = (await book.rpc('modelDownloadStatus')).choices;
    test.skip(!choices.some((m: Row) => m.label === 'Inkling 2 Mini' && m.installedCopy), 'Needs Inkling in a standard notebook.');
    await openCompanion(page, async (op, args) => {
      calls.push(op);
      return nativeWindow.has(op) ? null : book.rpc(op, args);
    });
    await page.getByRole('button', {name: 'Use Inkling 2 Mini'}).click();
    await expect(page.getByRole('heading', {name: 'Remember what you’ve seen?'})).toBeVisible({timeout: 120000});
    await page.getByRole('button', {name: 'Keep it off'}).click();
    await expect(page.getByRole('textbox', {name: 'Your question'})).toBeFocused();
    const state = await book.rpc('activitySettings');
    expect(state.localModel.name).toMatch(/Inkling/);
    expect(state.enabled).toBe(false);
    expect(calls).toContain('useInstalledModel');
    expect(calls).not.toContain('downloadBundled');
  } finally { await closeNotebook(book); }
});

test('reading only on summon survives a restart and never starts the observer', async ({page}) => {
  let book = await fixtureNotebook();
  let screenPermission = false;
  try {
    await book.rpc('companionSetup', {step: 'screen'});
    await openCompanion(page, async (op, args) => {
      if (nativeWindow.has(op)) return null;
      if (op === 'activityPermission') return screenPermission;
      const result = await book.rpc(op, args);
      return op === 'activitySettings' ? {...result, screenPermission, localModel: {name:'Local test model'}} : result;
    });
    await page.getByRole('button', {name: 'Only when I ask', exact: true}).click();
    await expect(page.getByRole('heading', {name: 'Read only when you ask.'})).toBeVisible();
    await page.getByRole('button', {name: 'Allow Screen Recording'}).click();
    await expect(page.getByRole('status')).toContainText('System Settings');
    expect((await book.rpc('activitySettings')).scope).not.toBe('on-demand');
    screenPermission = true;
    await page.reload();
    await page.getByRole('button', {name: 'Use the shortcut only'}).click();
    await expect(page.getByRole('textbox', {name: 'Your question'})).toBeFocused();
    expect(await book.rpc('activitySettings')).toMatchObject({scope: 'on-demand', enabled: false, companionSetup: 'ready'});
    const closed = once(book.core, 'close');
    book.core.stdin.end();
    await closed;
    book = await fixtureNotebook(false, undefined, book.folder);
    await page.reload();
    await book.rpc('fixtureActivity', {source: 'display', title: 'Unasked window', body: 'Weekend brush lettering starts at 10 am.'});
    expect((await book.rpc('activityJournal')).events).toEqual([]);
    await page.getByRole('button', {name: 'What Beside knows'}).click();
    await page.getByRole('navigation', {name: 'Beside menu'}).getByRole('button', {name: 'Sources'}).click();
    const sources = page.getByRole('region', {name: 'Screen access'});
    await expect(sources.getByText('Only when you ask', {exact: true})).toBeVisible();
    await sources.getByRole('button', {name: 'Turn off', exact: true}).click();
    await expect(sources.getByText('Observation paused')).toBeVisible();
    expect(await book.rpc('activitySettings')).toMatchObject({scope: 'selected', enabled: false});
    await expect(book.rpc('activityAsk', {text: 'What does that say?', onDemand: true, gesture: 'revoked'})).rejects.toThrow(/no longer available/);
  } finally { await closeNotebook(book); }
});

test('public search needs no control and a private request stays local', async ({page}) => {
  const book = await fixtureNotebook();
  try {
    await book.rpc('companionSetup', {step: 'ready'});
    let last: Row = {};
    let result: Row = {};
    let previews = 0;
    await openCompanion(page, async (op, args) => {
      if (nativeWindow.has(op)) return null;
      if (op === 'activityRecallPreview') previews++;
      if (op !== 'activityAsk') return book.rpc(op, args);
      last = args;
      // A floating sheet may still have a pointed window when the user clarifies a public topic.
      const request = args.text === 'HTTP/3 status'
        ? {...args, gesture: 'expired', onDemand: true, selection: 'private screen text'}
        : args;
      result = await book.rpc(op, request);
      return result;
    });
    const field = page.getByRole('textbox', {name: /Your question|Follow up/});
    const search = page.getByRole('button', {name: 'Search public web'});
    await expect(search).toHaveCount(0);
    async function privateLookup() {
      await field.fill('/web Find this in my email');
      await expect(search).toHaveCount(0);
      await field.press('Enter');
      await expect(page.locator('.activity-turn .reply').last()).toContainText('What public topic');
      expect(last.forceWeb).toBe(true);
      expect(last.publicQuery).toBeUndefined();
    }
    await privateLookup();
    await field.fill('Remember that I prefer short recipes.');
    await field.press('Enter');
    await expect(page.locator('.activity-turn .reply').last()).toContainText(/remember|saved|short recipes/i);
    expect(last.forceWeb).toBe(false);
    if (process.env.BESIDE_LIVE_SEARCH === '1') {
      await privateLookup();
      const before = previews;
      await field.fill('HTTP/3 status');
      await field.press('Enter');
      await expect.poll(() => result.publicQuery, {timeout: 90000}).toBe('HTTP/3 status');
      expect(result.sources).toEqual([]);
      expect(result.notes).toEqual([]);
      expect(result.pointLine).toBe('');
      expect(result.webSources.length).toBeGreaterThan(0);
      expect(previews).toBe(before);
    }
  } finally {
    await closeNotebook(book);
  }
});
