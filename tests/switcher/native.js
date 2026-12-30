// Exercise the packaged GI calling convention, including hidden array lengths.
import Switcher from 'gi://A5Switcher?version=1.0';

function equal(actual, expected) {
    if (JSON.stringify(actual) !== JSON.stringify(expected))
        throw new Error(`Got ${JSON.stringify(actual)}, expected ${JSON.stringify(expected)}`);
}

equal(Switcher.order([], -1, false), [[], 0]);
equal(Switcher.order([12, 12, 19, 44, 19, 5], 19, true), [[2, 0, 3, 5], 3]);
equal(Switcher.order([0xffffffff, 7], -1, false), [[0, 1], 0]);
equal(Switcher.order([7, 0xffffffff], 0xffffffff, false), [[1, 0], 1]);
equal(Switcher.order(Array(65537).fill(1), 1, false), [[], 0]);
equal(Switcher.layout(800, 600, 1, 20, 25), [4, 4, 170, 87, 1]);
equal(Switcher.preview(1920, 1080, 320, 202), [320, 180]);
equal(Switcher.viewport(45, 44, 8, 5, 0), [1, 6, 5, 4]);
equal(Switcher.cycle(45, 0, true), 44);
equal(Switcher.navigate(45, 0, 8, 5, 0xff53, true), 44); // Right in RTL
equal(Switcher.navigate(45, 0, 8, 5, 0xff1b, false), -1); // Escape
print('Switcher Rust library and GJS bindings passed');
