-- Search also reduces words with the English rules, and ignores the English small words (ADR-024).
-- Every name is qualified: a restore computes the stored columns with an empty search_path.

-- Words in plain letters only: a word with an accent is not English, and gets no English stem.
CREATE TEXT SEARCH CONFIGURATION public.helvyx_english (PARSER = pg_catalog."default");
ALTER TEXT SEARCH CONFIGURATION public.helvyx_english
    ADD MAPPING FOR asciiword, asciihword, hword_asciipart WITH pg_catalog.english_stem;

-- The words that can be an English form: companies, company, stopped, running. The other words need no English stem:
-- the word as written and its French stem find them. Without this, « interne » would find « international ».
-- Not after a, i or o: there, the French stemmer also keeps the « s », which is often part of the word (« mois » is not
-- « moi »). Not « evening »: its stem is the one of « événement ».
-- NFC: an accent typed apart would cut the word (« unions » in « réunions »).
CREATE FUNCTION public.english_forms(words text) RETURNS text
LANGUAGE sql IMMUTABLE AS $$
    SELECT string_agg(form[1], ' ')
    FROM regexp_matches(normalize(words, NFC), '\m[a-z]+(?:y|[^aio\W]s|ed|ing)\M', 'gi') AS form
    WHERE lower(form[1]) NOT IN ('evening', 'evenings')
$$;

-- As in 0001, with the English stems. OFFSET 0 keeps the subquery apart: otherwise search_words, the slowest part,
-- runs again for each use of w.
CREATE OR REPLACE FUNCTION public.search_vector(raw text) RETURNS tsvector
LANGUAGE sql IMMUTABLE AS $$
    SELECT to_tsvector('public.helvyx_simple'::regconfig, w) || to_tsvector('public.helvyx_fr'::regconfig, w)
        || to_tsvector('public.helvyx_english'::regconfig, coalesce(public.english_forms(w), ''))
    FROM (SELECT public.search_words(left(raw, 150000)) AS w OFFSET 0) AS t
$$;

-- As in 0011, with the English stem and the English small words.
CREATE OR REPLACE FUNCTION public.search_query(raw text) RETURNS tsquery
LANGUAGE plpgsql STABLE AS $$
DECLARE
    -- Folded: « à » is « a ».
    small CONSTANT text[] := '{le,la,les,l,de,du,des,d,un,une,au,aux,a,et,ou,en,dans,sur,sous,sans,pour,par,avec,
        ce,cet,cette,ces,mon,ton,son,ma,ta,sa,mes,tes,ses,notre,votre,leur,leurs}';
    -- Not folded: « thé » is not « the ». « these » is not here: it is also « thèse » without its
    -- accent. The French meaning wins: « an », « as », « but » and « or » are not here.
    small_en CONSTANT text[] := '{the,this,that,those,and,of,to,in,on,at,by,for,from,with,without,into,
        my,your,his,her,its,our,their,s}';
    word   text;
    typed  tsquery;
    term   tsquery;
    stem   tsquery;
    every  tsquery;
    out    tsquery;
BEGIN
    FOREACH word IN ARRAY regexp_split_to_array(trim(public.search_words(left(raw, 1000))), '\s+') LOOP
        CONTINUE WHEN word = '';
        typed := to_tsquery('public.helvyx_simple', quote_literal(left(word, 200)) || ':*');
        CONTINUE WHEN numnode(typed) = 0;
        term := typed;
        FOREACH stem IN ARRAY ARRAY[plainto_tsquery('public.helvyx_fr', left(word, 200)),
                plainto_tsquery('public.helvyx_english', public.english_forms(left(word, 200)))] LOOP
            IF numnode(stem) > 0 AND stem::text || ':*' <> typed::text THEN
                term := term || stem;
            END IF;
        END LOOP;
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
