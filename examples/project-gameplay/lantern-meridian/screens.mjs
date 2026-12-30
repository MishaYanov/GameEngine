// All screens are ordinary editable UI documents.
export function screens(asset) {
    const ids = {}, records = [];
    const cream = [.98, .93, .8, 1], gold = [1, .72, .24, 1], cyan = [.39, .91, .94, 1];
    const label = (id, text, y, color = cream, x = 0, width = 520) => ({
        id, label: id, kind: 'label', text, anchor: [.5, .5], pivot: [.5, .5],
        offset: [x, y], size: [width, 38], color
    });
    const bound = (id, key, y, x = 0) => ({...label(id, '', y, cyan, x, 80),
        binding: {source: 'gameplay', target: key, field: 'value'}});
    const button = (action, text, y) => ({...label(action, text, y, [.11, .34, .39, 1], 0, 240), kind: 'button', action});
    function page(name, title, footer, contents) {
        const id = '0cad4977-9d8b-4392-8832-7030efe4d40' + records.length;
        const widgets = [
            {...label('backdrop', '', 0, [.018, .036, .08, .96]), kind: 'panel', size: [600, 430]},
            label('title', title, -165, gold), ...contents, label('footer', footer, 168, cyan),
        ];
        const bytes = Buffer.from(JSON.stringify({schema_version: 1, reference_size: [1280, 720], widgets}, null, 2));
        records.push(asset(id, 'ui/' + name + '.ui.json', 'ui_document', bytes));
        ids[name] = id;
    }
    page('menu', 'LANTERN MERIDIAN', 'E   Continue     Q   Close', [
        label('map', 'Woodland    /    Workshop    /    Observatory', -64),
        label('keys', 'I   Inventory       B   Field book       V   Compass', 0),
        label('restore', 'R   Retry from the last checkpoint', 64),
    ]);
    page('inventory', 'Inventory   /   Collected relics', 'I or Q   Close', [
        label('legend', '101   Ember         202   Charged lens', -85),
        ...Array.from({length: 4}, (_, i) => bound('slot-' + i, 'bag.item.' + (i + 1), -28 + i * 36)),
        label('total', 'Total', 123, cream, -32, 110), bound('quantity', 'bag.count', 123, 64),
    ]);
    page('book', 'Field book    /    I', 'E   Next page     Q   Close', [
        label('text', 'Duck below the fallen trunk with C and W.', -38),
        label('hint', 'Carry the last ember through the brass gate.', 14),
    ]);
    page('notes', 'Field book    /    II', 'E   First page     Q   Close', [
        label('text', 'Step right until the shield clears the lens.', -38),
        label('hint', 'Kindle the sun before the darkness returns.', 14),
    ]);
    page('compass', 'Compass    /    Quarter speed', 'Pointer or F   Choose     E   Open     Q   Cancel', [
        label('north', '1   Inventory', -94, cream, 0, 156),
        label('east', '2   Book', 0, cream, 150, 126),
        label('south', '3   Menu', 94, cream, 0, 126),
        label('west', '4   Return', 0, cream, -150, 126),
        bound('sector', 'sector', 0),
    ]);
    page('pause', 'The journey is paused', 'Esc   Return to the game', [
        button('resume', 'Resume', -60), button('restart', 'Restart', 0), button('quit', 'Quit', 60),
    ]);
    return {ids, records};
}
