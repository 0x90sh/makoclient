
    #[test]
    fn k0_the_split_tree_offers_the_same() {
        use mako_protocol::Packet;
        use mako_protocol::v774::play::clientbound::Commands;
        let pairs: [(&[u8], &[u8]); 2] = [
            (include_bytes!("../k0/old-true.bin"), include_bytes!("../k0/new-true.bin")),
            (include_bytes!("../k0/old-false.bin"), include_bytes!("../k0/new-false.bin")),
        ];
        let lines = include_str!("../k0/lines.txt");
        let mut count = 0;
        for (old, new) in pairs {
            let mut lookups = RegistryLookups::empty();
            let names = |names: &[&str]| names.iter().map(|n| (*n).to_string()).collect::<Vec<_>>();
            lookups.set_names("minecraft:item", &names(&["minecraft:diamond", "minecraft:stone"]));
            lookups.set_names("minecraft:block", &names(&["minecraft:stone", "minecraft:chest"]));
            lookups.set_names("minecraft:entity_type", &names(&["minecraft:cow", "minecraft:pig"]));
            let [old, new] = [old, new].map(|bytes| {
                let commands = Commands::decode(bytes).unwrap();
                let known = KnownNames::new(&commands.nodes, &lookups);
                let mut offered = Names::default();
                offered.read(&commands.nodes, &lookups);
                let tree = CommandTree::new(commands.nodes, commands.root);
                (tree, known, offered)
            });
            let lang = lang();
            for line in lines.lines() {
                let whole = format!("/{line}");
                let ends = whole.char_indices().map(|(at, c)| at + c.len_utf8());
                for end in ends {
                    let typed = &whole[..end];
                    let all = |(tree, known, names): &(CommandTree, KnownNames, Names)| {
                        (
                            tree.offers(known, names, typed),
                            tree.bare_offers(known, names, &typed[1..]),
                            [true, false].map(|offered| {
                                CommandLine::read(tree, known, typed, typed.len(), offered, &lang)
                            }),
                            CommandLine::read(tree, known, &whole, end, false, &lang),
                            format!("{:?}", tree.doubt(known, &typed[1..])),
                        )
                    };
                    assert_eq!(all(&old), all(&new), "{typed}");
                    count += 1;
                }
            }
        }
        println!("k0: {count} lines alike");
        assert!(count > 10_000);
    }
