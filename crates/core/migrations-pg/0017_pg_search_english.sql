-- Search also reduces words with the English rules, and ignores the English small words (ADR-024).
-- Every name is qualified: a restore computes the stored columns with an empty search_path.

-- For the snippets only: plain English.
CREATE TEXT SEARCH CONFIGURATION public.helvyx_english (PARSER = pg_catalog."default");
ALTER TEXT SEARCH CONFIGURATION public.helvyx_english
    ADD MAPPING FOR asciiword, asciihword, hword_asciipart WITH pg_catalog.english_stem;

-- Words that look like an English form and are not one (« evening » has the stem of « événement »), or that are also French
-- with another meaning: the French one wins (ADR-024). The second line is for the words in -e of search_query.
CREATE FUNCTION public.not_english(word text) RETURNS boolean
LANGUAGE sql IMMUTABLE AS $$
    SELECT lower(word) = ANY ('{evening,during,pied,sied,poing,coing,planning,camping,parking,smoking,pressing,building,
        casting,standing,living,lifting,training,dressing,footing,putting,oued,lied,seing,parties,amies,manies,maries,caries,pries,lies,
        tire,file,lie,rate,ride,store,gaze,mate,bite,pine,cure,fade,case,tape,plate,rave,rape,bribe}'::text[])
$$;

-- The English stems of companies, company, stopped and running, each after the mark « ǂ », a letter that nobody types:
-- without it, « petit » would find « petting », because the French stem of one is the English stem of the other.
-- The other words need no English stem: the word as written and its French stem find them.
-- The letters are written out and the accents composed (NFC): the rule is the same whatever the locale of the database.
CREATE FUNCTION public.english_stems(words text) RETURNS text
LANGUAGE sql IMMUTABLE AS $$
    SELECT string_agg('ǂ' || (ts_lexize('pg_catalog.english_stem', word[1]))[1], ' ')
    FROM regexp_matches(normalize(words, NFC), '[0-9A-Za-zÀ-ɏ]+', 'g') AS word
    WHERE word[1] ~ '^[A-Za-z]*([yY]|[iI][eE][sS]|[eE][dD]|[iI][nN][gG])$'
      AND NOT public.not_english(word[1])
$$;

-- As in 0001, with the English stems. OFFSET 0 keeps the subquery apart: otherwise search_words, the slowest part,
-- runs again for each use of w.
CREATE OR REPLACE FUNCTION public.search_vector(raw text) RETURNS tsvector
LANGUAGE sql IMMUTABLE AS $$
    SELECT to_tsvector('public.helvyx_simple'::regconfig, w) || to_tsvector('public.helvyx_fr'::regconfig, w)
        || to_tsvector('public.helvyx_simple'::regconfig, coalesce(public.english_stems(w), ''))
    FROM (SELECT public.search_words(left(raw, 150000)) AS w OFFSET 0) AS t
$$;

-- As in 0011, with the English stem and the English small words.
CREATE OR REPLACE FUNCTION public.search_query(raw text) RETURNS tsquery
LANGUAGE plpgsql STABLE AS $$
DECLARE
    -- Folded: « à » is « a ».
    small CONSTANT text[] := '{le,la,les,l,de,du,des,d,un,une,au,aux,a,et,ou,en,dans,sur,sous,sans,pour,par,avec,
        ce,cet,cette,ces,mon,ton,son,ma,ta,sa,mes,tes,ses,notre,votre,leur,leurs}';
    -- Not folded: « thé » is not « the ». « these » is not here: it is also « thèse » without its accent. The French
    -- meaning wins: « an », « as », « but » and « or » are not here.
    small_en CONSTANT text[] := '{the,this,that,those,and,of,to,in,on,at,by,for,from,with,without,into,
        my,your,his,her,its,our,their,s,is,be,it,you}';
    word    text;
    term    tsquery;
    stem    tsquery;
    english text;
    every   tsquery;
    out     tsquery;
BEGIN
    FOREACH word IN ARRAY regexp_split_to_array(trim(public.search_words(left(raw, 1000))), '\s+') LOOP
        CONTINUE WHEN word = '';
        term := to_tsquery('public.helvyx_simple', quote_literal(left(word, 200)) || ':*');
        CONTINUE WHEN numnode(term) = 0;
        stem := plainto_tsquery('public.helvyx_fr', left(word, 200));
        IF numnode(stem) > 0 AND stem::text || ':*' <> term::text THEN
            term := term || stem;
        END IF;
        english := public.english_stems(left(word, 200));
        IF english IS NOT NULL THEN
            term := term || plainto_tsquery('public.helvyx_simple', english);
            -- « running » also finds « run », which has no English stem of its own. Without the mark, it can meet a
            -- French word: not_english() has the French nouns with this problem.
            IF word ~* '(ed|ing)$' THEN
                term := term || plainto_tsquery('public.helvyx_simple', ltrim(english, 'ǂ'));
            END IF;
        ELSIF word ~* '^[a-z]+e$' AND NOT public.not_english(word)
            AND ts_lexize('pg_catalog.english_stem', word) = ARRAY[lower(word)] THEN
            -- « write » also finds « writing ».
            term := term || plainto_tsquery('public.helvyx_simple', 'ǂ' || word);
        END IF;
        every := CASE WHEN every IS NULL THEN term ELSE every && term END;
        CONTINUE WHEN public.fold_text(word) = ANY (small) OR lower(word) = ANY (small_en);
        out := CASE WHEN out IS NULL THEN term ELSE out && term END;
    END LOOP;
    RETURN coalesce(out, every);
END
$$;

-- A stored column does not follow its function: compute the five again. Both steps in one ALTER TABLE rewrite the
-- table once, and dropping the column drops its index. PostgreSQL 16 cannot change the expression in place.
ALTER TABLE public.notes DROP COLUMN search, ADD COLUMN search tsvector
    GENERATED ALWAYS AS (public.search_ranked(title, tags, body_md)) STORED;
CREATE INDEX notes_search ON public.notes USING gin (search);

ALTER TABLE public.tasks DROP COLUMN search, ADD COLUMN search tsvector
    GENERATED ALWAYS AS (public.search_ranked(title, labels, description)) STORED;
CREATE INDEX tasks_search ON public.tasks USING gin (search);

ALTER TABLE public.documents DROP COLUMN search, ADD COLUMN search tsvector
    GENERATED ALWAYS AS (public.search_ranked(title, '', '')) STORED;
CREATE INDEX documents_search ON public.documents USING gin (search);

ALTER TABLE public.events DROP COLUMN search, ADD COLUMN search tsvector
    GENERATED ALWAYS AS (public.search_ranked(title, coalesce(location, ''), coalesce(description, ''))) STORED;
CREATE INDEX events_search ON public.events USING gin (search);

ALTER TABLE public.items DROP COLUMN search, ADD COLUMN search tsvector
    GENERATED ALWAYS AS (public.search_ranked(title, coalesce(summary, ''), coalesce(body_md, ''))) STORED;
CREATE INDEX items_search ON public.items USING gin (search);
