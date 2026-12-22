/// The examples of the layout contract (`CONTRACT-v1.md` §9), each as the text between the braces.
pub const EXAMPLES: [&str; 8] = [
    "deck: split 26% ; stagger: 0 0.4u 1.2u 0 ; shape: squircle 9 ; key class=space: shape pill span 3u
     key half=right: fill @deck2 ; bar: line 46 ; cell: pill plate 18% ; cell selected: fill @pill ; chevron: end",
    "deck: arc 600 64deg ; hit: nearest ; shape: rrect 10 ; key class=space: shape pill span 4u
     bar: arc 680 58deg ; cell: pill plate 12% ; cell selected: fill @pill ; chevron: top",
    "deck: grid ; stagger: 0 0 0 0 ; pitch: gap 1 row 2 ; shape: rect ; key role=character: fill @ivory ink @ebony
     key row=0: size 0.6u x 0.6row nudge 0.5u 0row fill @ebony ink @ivory ; bar: line 40 ; cell: ticket gap 1",
    "for keypad { deck: keypad ; pitch: gap 8 row 8 ; shape: circle ; key role=utility: shape rrect 14 fill @slate
     key class=return: fill @accent ; bar: line 58 ; cell: rect plate 100% fill @lcd ink @lcdOn ; chevron: none }",
    "deck: split 34% ; hit: nearest ; shape: circle ; key class=space|lang|page: shape pill fill @plastic2
     bar: float 60% ; cells: single ; cell: circle plate 25% ; chevron: cat",
    "deck: hex ; hit: nearest ; shape: hex ; pitch: gap 3 ; key row=odd: fill @honey2 ; key class=space: shape pill span 4u
     bar: line 48 ; cells: wrap 2 ; cell: hex plate 20% ; cell selected: fill @honey ; idle mark: hex 30",
    "deck: grid ; stagger: 0 0.35u 0.7u 1.05u ; hit: nearest ; shape: circle ; balloon: inset
     key role=character: size 0.86u x 0.9row legend 0.8 ; key class=space: shape rrect 4 span 5u ; bar: line 44 ; cell: ticket ; cell first: fill @paper2",
    "deck: grid ; stagger: 0 0 0 0 ; pitch: gap 4 row 4 margin 6 ; shape: rrect 3 ; key col=4|5: fill @home
     key edge=first|last: fill @mod ; bar: column right 64 ; cell: rect plate 10% ; chevron: top",
];

