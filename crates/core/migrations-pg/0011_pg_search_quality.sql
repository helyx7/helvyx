-- Better questions to the search: the French small words and the curly apostrophe.
-- Every name is qualified: a restore computes the stored columns with an empty search_path.

-- As in 0001, with the curly apostrophe. The stored vectors stay right: the parser already splits « l’examen »
-- in two words, only a question kept it whole.
CREATE OR REPLACE FUNCTION public.search_words(raw text) RETURNS text
LANGUAGE sql IMMUTABLE AS $$
    SELECT translate(raw, $c$./\-_:@&?=#%+~|'"<>*,;!()[]{}$^`’$c$, repeat(' ', 33))
$$;

-- As in 0006, without the small words: « les examens » also finds « Examen de chimie ». A question made of small
-- words only keeps them.
CREATE OR REPLACE FUNCTION public.search_query(raw text) RETURNS tsquery
LANGUAGE plpgsql STABLE AS $$
DECLARE
    -- Folded: « à » is « a ».
    small CONSTANT text[] := '{le,la,les,l,de,du,des,d,un,une,au,aux,a,et,ou,en,dans,sur,sous,sans,pour,par,avec,
        ce,cet,cette,ces,mon,ton,son,ma,ta,sa,mes,tes,ses,notre,votre,leur,leurs}';
    word  text;
    term  tsquery;
    stem  tsquery;
    every tsquery;
    out   tsquery;
BEGIN
    FOREACH word IN ARRAY regexp_split_to_array(trim(public.search_words(left(raw, 1000))), '\s+') LOOP
        CONTINUE WHEN word = '';
        term := to_tsquery('public.helvyx_simple', quote_literal(left(word, 200)) || ':*');
        CONTINUE WHEN numnode(term) = 0;
        stem := plainto_tsquery('public.helvyx_fr', left(word, 200));
        IF numnode(stem) > 0 AND stem::text || ':*' <> term::text THEN
            term := term || stem;
        END IF;
        every := CASE WHEN every IS NULL THEN term ELSE every && term END;
        CONTINUE WHEN public.fold_text(word) = ANY (small);
        out := CASE WHEN out IS NULL THEN term ELSE out && term END;
    END LOOP;
    RETURN coalesce(out, every);
END
$$;
