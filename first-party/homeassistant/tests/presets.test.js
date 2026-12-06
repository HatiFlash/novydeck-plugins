'use strict';
// node --test first-party/homeassistant/tests
const test = require('node:test');
const assert = require('node:assert/strict');
const P = require('../../plugins/com.novydeck.homeassistant.sdPlugin/presets.js');

test('chaque préréglage de la table fait l\'aller-retour build → match', () => {
  let n = 0;
  for (const dom of Object.keys(P.TABLE)) {
    for (const p of P.TABLE[dom]) {
      let value = null;
      if (p.param) value = p.param.type === 'choice' ? 'x' : p.param.def;
      const out = P.build(p, value, null);
      assert.ok(out, `${dom}/${p.id} build`);
      const back = P.match(dom, out.domain, out.service, out.data);
      assert.ok(back, `${dom}/${p.id} match`);
      assert.equal(back.preset.id, p.id, `${dom}/${p.id} identité`);
      assert.equal(back.value, value, `${dom}/${p.id} valeur`);
      assert.ok(p.label.en && p.label.fr, `${dom}/${p.id} libellés FR/EN`);
      n++;
    }
  }
  assert.ok(n >= 40, 'table non vide: ' + n);
});

test('lumière : actions et données exactes', () => {
  const L = (id) => P.byId('light', id);
  assert.deepEqual(P.build(L('on')), { domain: 'light', service: 'turn_on', data: '' });
  assert.deepEqual(P.build(L('off')), { domain: 'light', service: 'turn_off', data: '' });
  assert.deepEqual(P.build(L('toggle')), { domain: 'light', service: 'toggle', data: '' });
  assert.deepEqual(P.build(L('brightness'), 40), { domain: 'light', service: 'turn_on', data: '{"brightness_pct":40}' });
  assert.deepEqual(P.build(L('color_temp'), 3000), { domain: 'light', service: 'turn_on', data: '{"color_temp_kelvin":3000}' });
});

test('paramètres bornés : hors limites ou non entier refusés', () => {
  const b = P.byId('light', 'brightness');
  for (const bad of [0, 101, 12.5, '', 'abc', null, NaN]) assert.equal(P.build(b, bad), null, String(bad));
  assert.ok(P.build(b, 1) && P.build(b, 100));
  const t = P.byId('climate', 'temperature');
  assert.equal(P.build(t, 4.5), null);
  assert.equal(P.build(t, 21.5).data, '{"temperature":21.5}');
});

test('volume : pourcentage ↔ fraction Home Assistant', () => {
  const v = P.byId('media_player', 'volume');
  assert.equal(P.build(v, 30).data, '{"volume_level":0.3}');
  assert.equal(P.build(v, 7).data, '{"volume_level":0.07}');
  assert.equal(P.match('media_player', 'media_player', 'volume_set', '{"volume_level":0.07}').value, 7);
  assert.equal(P.match('media_player', 'media_player', 'volume_set', '{"volume_level":0.3}').value, 30);
});

test('couper / rétablir le son se distinguent par is_volume_muted', () => {
  assert.equal(P.match('media_player', 'media_player', 'volume_mute', '{"is_volume_muted":true}').preset.id, 'mute');
  assert.equal(P.match('media_player', 'media_player', 'volume_mute', '{"is_volume_muted":false}').preset.id, 'unmute');
  assert.equal(P.match('media_player', 'media_player', 'volume_mute', ''), null);
});

test('domaines de service : propre domaine, scene/script, cover, lock, vacuum', () => {
  assert.equal(P.build(P.byId('switch', 'toggle')).domain, 'switch');
  assert.equal(P.build(P.byId('fan', 'on')).domain, 'fan');
  assert.equal(P.build(P.byId('scene', 'activate')).domain, 'scene');
  assert.equal(P.build(P.byId('script', 'run')).service, 'turn_on');
  assert.equal(P.build(P.byId('automation', 'trigger')).service, 'trigger');
  assert.equal(P.build(P.byId('cover', 'position'), 0).data, '{"position":0}');
  assert.equal(P.build(P.byId('lock', 'unlock')).service, 'unlock');
  assert.equal(P.build(P.byId('vacuum', 'return')).service, 'return_to_base');
  assert.equal(P.build(P.byId('input_button', 'press')).domain, 'input_button');
});

test('choix (input_select, climate) : texte libre accepté, vide refusé', () => {
  const o = P.byId('input_select', 'option');
  assert.equal(P.build(o, 'Soirée').data, '{"option":"Soirée"}');
  assert.equal(P.build(o, '  '), null);
  assert.equal(P.match('input_select', 'input_select', 'select_option', '{"option":"Soirée"}').value, 'Soirée');
  assert.equal(P.match('select', 'select', 'select_option', '{"option":""}'), null);
  assert.equal(P.build(P.byId('climate', 'hvac_mode'), 'heat').data, '{"hvac_mode":"heat"}');
});

test('input_number : bornes issues de l\'entité', () => {
  const s = P.byId('input_number', 'set');
  assert.equal(P.build(s, 50, { min: 0, max: 40 }), null);
  assert.equal(P.build(s, 35, { min: 0, max: 40 }).data, '{"value":35}');
  assert.equal(P.match('input_number', 'input_number', 'set_value', '{"value":1234}').value, 1234);
});

test('compatibilité : réglages existants non reconnus restent personnalisés', () => {
  // données supplémentaires, clé inconnue, JSON invalide, entity_id dans les données
  assert.equal(P.match('light', 'light', 'turn_on', '{"brightness":128}'), null);
  assert.equal(P.match('light', 'light', 'turn_on', '{"brightness_pct":40,"transition":2}'), null);
  assert.equal(P.match('light', 'light', 'turn_on', '{"entity_id":"light.x"}'), null);
  assert.equal(P.match('light', 'light', 'turn_on', '{oops'), null);
  assert.equal(P.match('light', 'light', 'turn_on', '[]'), null);
  assert.equal(P.match('light', 'light', 'turn_on', '{"brightness_pct":150}'), null);
  assert.equal(P.match('light', 'light', 'turn_on', '{"brightness_pct":"40"}'), null);
  // service d'un autre domaine que l'entité
  assert.equal(P.match('light', 'switch', 'turn_on', ''), null);
  // domaine sans préréglage
  assert.equal(P.match('sensor', 'sensor', 'turn_on', ''), null);
  assert.equal(P.match('', 'light', 'turn_on', ''), null);
});

test('reconnaissance d\'une touche existante (données vides ou {})', () => {
  assert.equal(P.match('light', 'light', 'turn_off', '').preset.id, 'off');
  assert.equal(P.match('light', 'light', 'turn_off', ' {} ').preset.id, 'off');
  assert.equal(P.match('light', 'light', 'turn_on', '{"brightness_pct":40}').value, 40);
  assert.equal(P.match('light', ' light ', 'toggle', undefined).preset.id, 'toggle');
});

test('helpers : domaine d\'entité, vide, libellés', () => {
  assert.equal(P.domainOf('light.salon'), 'light');
  assert.equal(P.domainOf('../x'), '');
  assert.equal(P.domainOf(''), '');
  assert.equal(P.isEmpty('', ' ', ''), true);
  assert.equal(P.isEmpty('light', '', ''), false);
  assert.equal(P.first('light').id, 'on');
  assert.equal(P.first('sensor'), null);
  assert.equal(P.label(P.byId('light', 'on'), 'fr'), 'Allumer');
  assert.equal(P.label(P.byId('light', 'on'), 'en'), 'Turn on');
});

test('groupes : actions génériques homeassistant et aller-retour', () => {
  const g = P.forDomain(P.GROUP);
  assert.deepEqual(g.map((p) => p.id), ['on', 'off', 'toggle']);
  for (const p of g) {
    const out = P.build(p);
    assert.equal(out.domain, 'homeassistant');
    assert.equal(out.data, '');
    assert.equal(P.match(P.GROUP, out.domain, out.service, out.data).preset.id, p.id);
  }
  assert.equal(P.build(P.byId(P.GROUP, 'toggle')).service, 'toggle');
  // un service de lumière enregistré n'est pas une action de groupe : reste personnalisé
  assert.equal(P.match(P.GROUP, 'light', 'turn_on', ''), null);
  // les préréglages d'une entité ne changent pas
  assert.equal(P.build(P.byId('light', 'toggle')).domain, 'light');
});

test('Basculer une entité : « Basculer » d\'abord, jamais de Personnalisé, domaine inconnu → homeassistant.toggle', () => {
  const ids = (dom) => P.toggleChoices(dom).map((p) => p.id);
  assert.deepEqual(ids('light'), ['toggle', 'on', 'off', 'brightness', 'color_temp']);
  assert.deepEqual(ids(P.GROUP), ['toggle', 'on', 'off']);
  assert.deepEqual(ids('switch'), ['toggle', 'on', 'off']);
  // domaine sans toggle natif : premier préréglage pertinent, pas de toggle inventé
  assert.equal(ids('cover')[0], 'open');
  assert.ok(!ids('cover').includes('toggle'));
  assert.equal(ids('media_player')[0], 'playpause');
  // domaine inconnu ou vide : un seul choix, Basculer via homeassistant.toggle
  for (const dom of ['sensor', '', 'foo']) {
    const l = P.toggleChoices(dom);
    assert.equal(l.length, 1);
    const out = P.build(l[0]);
    assert.deepEqual([l[0].id, out.domain, out.service, out.data], ['toggle', 'homeassistant', 'toggle', '']);
  }
  assert.ok(!P.toggleChoices('light').some((p) => p.id === P.CUSTOM));
  // la table elle-même n'est pas réordonnée (le menu « Appeler un service » reste inchangé)
  assert.deepEqual(P.forDomain('light').map((p) => p.id).slice(0, 3), ['on', 'off', 'toggle']);
  // paramètre numérique conservé (%)
  const b = P.toggleChoices('light').find((p) => p.id === 'brightness');
  assert.equal(P.build(b, 40).data, '{"brightness_pct":40}');
});

test('quelles cartes et quels champs pour quelle action', () => {
  const A = P.ACTIONS;
  const tog = P.layout(A.toggle);
  assert.deepEqual([tog.kind, tog.autoCard, tog.serviceCard, tog.presets, tog.custom, tog.help, tog.refresh, tog.title],
    ['toggle', false, true, true, false, false, true, 'toggleTitle']);
  const state = P.layout(A.state);
  assert.deepEqual([state.kind, state.serviceCard, state.presets, state.custom, state.help, state.refresh, state.title],
    ['state', true, false, false, false, true, 'stateTitle']);
  const svc = P.layout(A.service);
  assert.deepEqual([svc.kind, svc.presets, svc.custom, svc.help, svc.title], ['service', true, true, true, 'serviceTitle']);
  const auto = P.layout(A.auto);
  assert.deepEqual([auto.autoCard, auto.serviceCard, auto.sceneCard, auto.entitiesCard, auto.target, auto.presets, auto.refresh], [true, false, false, true, false, false, false]);
  const sc = P.layout(A.scene);
  assert.deepEqual([sc.kind, sc.autoCard, sc.serviceCard, sc.sceneCard, sc.entitiesCard, sc.target, sc.presets, sc.custom, sc.help, sc.refresh, sc.title],
    ['scene', false, false, true, false, false, false, false, false, false, 'sceneTitle']);
  const sf = P.layout(A.scenes_folder);
  assert.deepEqual([sf.kind, sf.autoCard, sf.serviceCard, sf.sceneCard, sf.entitiesCard, sf.target, sf.presets, sf.custom, sf.help, sf.refresh, sf.title],
    ['scenes_folder', false, false, true, false, false, false, false, false, false, 'scenesFolderTitle']);
  // action absente ou inconnue : comme avant 1.2.1 (carte service complète)
  for (const a of ['', undefined, 'x']) {
    const l = P.layout(a);
    assert.equal(l.kind, 'service');
    assert.equal(l.sceneCard, false);
    assert.equal(l.entitiesCard, true);
  }
});

test('sources scènes : light.* expose effect_list et préserve accents/espaces sans déduplication incorrecte', () => {
  const entities = [
    {
      id: 'light.salon',
      name: 'Plafonnier Salon',
      domain: 'light',
      state: 'on',
      effect_list: ['Été', 'Ete', "Soirée d'été", "soirée d'été", 'Mode  1', 'Mode 1'],
    },
    {
      id: 'light.chambre',
      name: 'Chambre',
      domain: 'light',
      state: 'off',
      attributes: { effect_list: ['Réveil doux', 'Nuit étoilée'] },
    },
  ];
  const res = P.resolveSceneSource({ kind: 'light_effect', entity: 'light.salon' }, entities);
  assert.equal(res.ok, true);
  assert.equal(res.writable, true);
  assert.deepEqual(
    res.items.map((x) => x.label),
    ['Été', 'Ete', "Soirée d'été", "soirée d'été", 'Mode  1', 'Mode 1']
  );
  assert.equal(new Set(res.items.map((x) => x.id)).size, 6);

  const resAttr = P.resolveSceneSource({ kind: 'light_effect', entity: 'light.chambre' }, entities);
  assert.equal(resAttr.ok, true);
  assert.deepEqual(resAttr.items.map((x) => x.label), ['Réveil doux', 'Nuit étoilée']);

  const cmd = P.buildSceneCommand({ kind: 'light_effect', entity: 'light.salon', effect: "Soirée d'été" }, entities);
  assert.equal(cmd.ok, true);
  assert.equal(cmd.writable, true);
  assert.deepEqual(cmd.command, {
    domain: 'light',
    service: 'turn_on',
    data: { entity_id: 'light.salon', effect: "Soirée d'été" },
  });
});

test('sources scènes : select.* et input_select.* exposent options et construisent select_option', () => {
  const entities = [
    { id: 'select.ambiance_salon', name: 'Ambiance', domain: 'select', state: 'Cinéma', options: ['Cinéma', 'Cinema', 'Lecture calme'] },
    { id: 'input_select.mode_maison', name: 'Mode', domain: 'input_select', state: 'Présent', attributes: { options: ['Présent', 'Absent', 'Invités'] } },
  ];
  const r1 = P.resolveSceneSource({ kind: 'select_option', entity: 'select.ambiance_salon' }, entities);
  assert.equal(r1.ok, true);
  assert.deepEqual(r1.items.map((x) => x.label), ['Cinéma', 'Cinema', 'Lecture calme']);

  const c1 = P.buildSceneCommand({ kind: 'select_option', entity: 'select.ambiance_salon', option: 'Cinéma' }, entities);
  assert.deepEqual(c1.command, {
    domain: 'select',
    service: 'select_option',
    data: { entity_id: 'select.ambiance_salon', option: 'Cinéma' },
  });

  const r2 = P.resolveSceneSource({ kind: 'select_option', entity: 'input_select.mode_maison' }, entities);
  assert.deepEqual(r2.items.map((x) => x.label), ['Présent', 'Absent', 'Invités']);
  const c2 = P.buildSceneCommand({ kind: 'select_option', entity: 'input_select.mode_maison', option: 'Invités' }, entities);
  assert.deepEqual(c2.command, {
    domain: 'input_select',
    service: 'select_option',
    data: { entity_id: 'input_select.mode_maison', option: 'Invités' },
  });
});

test('sources scènes : scene.* sélection explicite et préfixe littéral sûr (aucune association auto)', () => {
  const entities = [
    { id: 'light.salon', name: 'Salon', domain: 'light', state: 'on', effect_list: ['Éclair'] },
    { id: 'scene.salon_soiree', name: "Salon — Soirée d'été", domain: 'scene', state: '2026-12-01' },
    { id: 'scene.salon_lecture', name: 'Salon — Lecture', domain: 'scene', state: '2026-12-01' },
    { id: 'scene.cuisine_matin', name: 'Cuisine — Matin', domain: 'scene', state: '2026-12-01' },
  ];
  // Sélection explicite unique
  const single = P.resolveSceneSource({ kind: 'scene', entity: 'scene.salon_soiree' }, entities);
  assert.equal(single.ok, true);
  assert.deepEqual(single.items.map((x) => [x.entity, x.label]), [['scene.salon_soiree', "Salon — Soirée d'été"]]);

  // Sélection explicite multiple
  const multi = P.resolveSceneSource({ kind: 'scene', entities: ['scene.cuisine_matin', 'scene.salon_lecture'] }, entities);
  assert.equal(multi.ok, true);
  assert.deepEqual(multi.items.map((x) => x.entity), ['scene.cuisine_matin', 'scene.salon_lecture']);

  // Préfixe sans ou avec domaine scene.
  const byShort = P.listScenesByPrefix(entities, 'salon_');
  assert.deepEqual(byShort.map((x) => x.id), ['scene.salon_soiree', 'scene.salon_lecture']);
  const byFull = P.resolveSceneSource({ kind: 'scene', prefix: 'scene.salon_' }, entities);
  assert.equal(byFull.ok, true);
  assert.deepEqual(byFull.items.map((x) => x.entity), ['scene.salon_soiree', 'scene.salon_lecture']);

  // Métacaractères regex traités littéralement (aucun crash, 0 match)
  for (const bad of ['', '   ', 'scene.', '.*', '(salon)+', '[a-z]+', '^scene.salon_']) {
    assert.deepEqual(P.listScenesByPrefix(entities, bad), []);
  }

  // Pas d'association automatique depuis une entité light.*
  const wrongDomain = P.resolveSceneSource({ kind: 'scene', entity: 'light.salon' }, entities);
  assert.equal(wrongDomain.ok, false);
  assert.equal(wrongDomain.writable, false);
  assert.deepEqual(wrongDomain.items, []);

  // Commande scene.turn_on
  const cmd = P.buildSceneCommand({ kind: 'scene', entity: 'scene.salon_soiree' }, entities);
  assert.equal(cmd.ok, true);
  assert.deepEqual(cmd.command, { domain: 'scene', service: 'turn_on', data: { entity_id: 'scene.salon_soiree' } });
});

test('pagination > 15 valeurs : accents/espaces préservés, pages stables et plafond 200', () => {
  const labels = Array.from({ length: 27 }, (_, i) => (i % 2 === 0 ? `Scène été ${i + 1}` : `Scene ete ${i + 1}`));
  const entities = [{ id: 'light.salon', name: 'Salon', domain: 'light', state: 'on', effect_list: labels }];
  const res = P.resolveSceneSource({ kind: 'light_effect', entity: 'light.salon' }, entities);
  assert.equal(res.items.length, 27);
  assert.equal(res.truncated, false);

  const p0 = P.paginateItems(res.items, 0, 12);
  assert.deepEqual([p0.page, p0.pageCount, p0.total, p0.hasPrev, p0.hasNext, p0.items.length], [0, 3, 27, false, true, 12]);
  const p1 = P.paginateItems(res.items, 1, 12);
  assert.deepEqual([p1.page, p1.hasPrev, p1.hasNext, p1.items.length], [1, true, true, 12]);
  const p2 = P.paginateItems(res.items, 2, 12);
  assert.deepEqual([p2.page, p2.hasPrev, p2.hasNext, p2.items.length], [2, true, false, 3]);
  // Bornage page hors limites
  assert.equal(P.paginateItems(res.items, 99, 12).page, 2);
  assert.equal(P.paginateItems(res.items, -5, 12).page, 0);
  // Reconstruction intégrale sans perte ni déduplication incorrecte
  const all = [...p0.items, ...p1.items, ...p2.items];
  assert.deepEqual(all.map((x) => x.label), labels);

  // Plafond maxItems (200)
  const huge = Array.from({ length: 250 }, (_, i) => `Effet ${i}`);
  const capped = P.resolveSceneSource({ kind: 'light_effect', entity: 'light.salon' }, [
    { id: 'light.salon', domain: 'light', state: 'on', effect_list: huge },
  ]);
  assert.equal(capped.items.length, P.FOLDER_MAX_ITEMS);
  assert.equal(capped.truncated, true);
});

test('garde-fou écriture : entité inconnue, hors ligne ou indisponible ne déclenche aucune écriture', () => {
  const entities = [
    { id: 'light.salon', domain: 'light', state: 'on', effect_list: ['Été'] },
    { id: 'light.off_net', domain: 'light', state: 'unavailable', effect_list: ['Été'] },
    { id: 'select.inconnu', domain: 'select', state: 'unknown', options: ['A'] },
    { id: 'scene.salon_nuit', domain: 'scene', state: 'unavailable', name: 'Nuit' },
  ];
  // Hors ligne global
  const offSrc = P.resolveSceneSource({ kind: 'light_effect', entity: 'light.salon' }, entities, { connected: false });
  assert.equal(offSrc.ok, false);
  assert.equal(offSrc.writable, false);
  assert.equal(offSrc.reason, 'offline');
  assert.deepEqual(offSrc.items, []);
  const offCmd = P.buildSceneCommand({ kind: 'light_effect', entity: 'light.salon', effect: 'Été' }, entities, { connected: false });
  assert.equal(offCmd.ok, false);
  assert.equal(offCmd.writable, false);
  assert.equal(offCmd.command, null);

  // Entité absente
  const missSrc = P.resolveSceneSource({ kind: 'light_effect', entity: 'light.inexistante' }, entities);
  assert.equal(missSrc.writable, false);
  assert.equal(missSrc.reason, 'unknown_entity');
  const missCmd = P.buildSceneCommand({ kind: 'scene', entity: 'scene.inexistante' }, entities);
  assert.equal(missCmd.writable, false);
  assert.equal(missCmd.command, null);

  // Entité unavailable / unknown
  for (const req of [
    { kind: 'light_effect', entity: 'light.off_net', effect: 'Été' },
    { kind: 'select_option', entity: 'select.inconnu', option: 'A' },
    { kind: 'scene', entity: 'scene.salon_nuit' },
  ]) {
    const s = P.resolveSceneSource(req, entities);
    assert.equal(s.writable, false);
    assert.equal(s.reason, 'unavailable');
    assert.deepEqual(s.items, []);
    const c = P.buildSceneCommand(req, entities);
    assert.equal(c.writable, false);
    assert.equal(c.command, null);
  }
});

test('dossier favoris et option active : favoris uniquement / en premier / tout, ordre conservé, option disparue', () => {
  const entities = [
    {
      id: 'input_select.mode_neon',
      domain: 'input_select',
      state: 'Neon world',
      options: ['Fixe', 'Iceland blue', 'Neon world', 'Dreamland', 'Party'],
    },
    {
      id: 'light.ecran_pc',
      domain: 'light',
      state: 'on',
      effect: 'Aurora',
      effect_list: ['Party', 'Aurora'],
    },
  ];
  const full = P.resolveSceneSource({ kind: 'select_option', entity: 'input_select.mode_neon' }, entities);
  assert.equal(full.ok, true);
  assert.deepEqual(full.items.map((i) => [i.label, i.active]), [
    ['Fixe', false],
    ['Iceland blue', false],
    ['Neon world', true],
    ['Dreamland', false],
    ['Party', false],
  ]);

  const only = P.resolveSceneSource({
    kind: 'select_option',
    entity: 'input_select.mode_neon',
    favorites: ['Party', 'Disparu', 'Neon world'],
    favorites_mode: 'favorites_only',
  }, entities);
  assert.equal(only.ok, true);
  assert.equal(only.total, 2);
  assert.deepEqual(only.items.map((i) => [i.id, i.label, i.active]), [
    ['0', 'Party', false],
    ['1', 'Neon world', true],
  ]);

  const first = P.resolveSceneSource({
    kind: 'select_option',
    entity: 'input_select.mode_neon',
    favorites: ['Party', 'Disparu', 'Neon world'],
    favorites_mode: 'favorites_first',
  }, entities);
  assert.deepEqual(first.items.map((i) => i.label), ['Party', 'Neon world', 'Fixe', 'Iceland blue', 'Dreamland']);

  const all = P.resolveSceneSource({
    kind: 'select_option',
    entity: 'input_select.mode_neon',
    favorites: ['Party'],
    favorites_mode: 'all',
  }, entities);
  assert.deepEqual(all.items.map((i) => i.label), ['Fixe', 'Iceland blue', 'Neon world', 'Dreamland', 'Party']);

  const light = P.resolveSceneSource({ kind: 'light_effect', entity: 'light.ecran_pc' }, entities);
  assert.deepEqual(light.items.map((i) => [i.label, i.active]), [['Party', false], ['Aurora', true]]);
});
