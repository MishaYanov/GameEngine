export function journey() {
    const actions = [{type: 'command', command: {type: 'start_play'}}];
    const expected = [];
    function mark(label, scene, score, completed = false) {
        actions.push({type: 'mark', label});
        expected.push([label, scene, score, completed]);
    }
    function hold(count, ...keys) {
        actions.push({type: 'keyboard_input', keys: keys.map(key => 'Key' + key)}, {type: 'tick', count});
    }
    function press(key) {
        hold(1, key);
        hold(3);
    }
    hold(2);
    hold(80, 'W');
    mark('blocked-by-log', 'woodland', 0);
    hold(114, 'W', 'C');
    hold(5);
    mark('gathered', 'woodland', 1);
    press('E');
    press('E');
    mark('blocked-by-shield', 'workshop', 1);
    hold(28, 'D');
    hold(10);
    press('E');
    mark('focused', 'workshop', 2);
    press('R');
    mark('retry', 'workshop', 2);
    press('M');
    mark('menu', 'workshop', 2);
    press('I');
    mark('inventory', 'workshop', 2);
    hold(8);
    press('Q');
    press('V');
    press('F');
    mark('ring', 'workshop', 2);
    press('E');
    mark('page-one', 'workshop', 2);
    hold(8);
    press('E');
    mark('page-two', 'workshop', 2);
    press('Q');
    mark('read-book', 'workshop', 2);
    press('E');
    hold(482);
    mark('defeated', 'observatory', 0);
    press('R');
    mark('recovered', 'workshop', 2);
    press('E');
    press('E');
    mark('aligning', 'observatory', 2);
    hold(95);
    mark('dawn', 'observatory', 3, true);
    press('Q');
    press('Q');
    mark('return', 'woodland', 1);
    press('E');
    press('E');
    mark('restored', 'observatory', 3, true);

    return {actions, expected, hold, mark};
}
