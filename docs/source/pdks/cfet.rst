.. SPDX-FileCopyrightText: 2026 aesc silicon
..
.. SPDX-License-Identifier: AGPL-3.0-or-later

CFET
====


Overview
--------

``cfet`` is a complementary-FET technology derived from :doc:`gt2n`: the NMOS
nanosheets are stacked over the PMOS ones on one gate, and the power runs on buried
rails. No CFET PDK is public. This one is the chipforge_cfet project's, which keeps
everything GT2N defines that stacking does not change and adds what stacking needs.
Its rules are extrapolated; they are not GT2N's and not a foundry's.

The decks translate chipforge_cfet's KLayout deck, ``decks/cfet.lydrc``, rule for
rule: 115 rule ids in 15 decks, one per layer family, under the ids that deck gives
them. There is one suite, ``main``. The PDK checks geometry only; chipforge_cfet's LVS
deck is not translated.

.. code-block:: console

   gdscheck run --process cfet --suite main --input cell.gds --topcell cell

The PDK stands alone instead of extending ``gt2n``: a PDK extends one level, and
``gt2n`` already extends :doc:`gt3`.


Layers
------

GATE, DUMMY, GCUT, BPR, VBPR, SDCON, VSD, VG and M0 to M2 keep GT2N's GDS numbers
and, where ``cfet.lydrc`` marks a rule ``[GT2N]``, GT2N's rules. The stack is drawn
on GDS 100 to 114:

.. list-table::
   :header-rows: 1

   * - Layer
     - GDS
     - Meaning
     - Rules
   * - ACT_B, ACT_T
     - 100, 101
     - Bottom-tier (PMOS) and top-tier (NMOS) sheets
     - GT2N's ACT rules, each tier on its own layer
   * - DUMMY_B, DUMMY_T
     - 102, 103
     - A gate inactive in one tier only
     - DUMMY's rules
   * - SDCON_B
     - 110
     - Bottom-tier contact; SDCON is the top tier's
     - SDCON's rules, against ACT_B
   * - VBPRT
     - 112
     - Top contact down to a rail, beside the bottom tier
     - VBPR's rules, and 5 nm to SDCON_B, 10 nm to ACT_B
   * - VSDB
     - 113
     - Bottom contact up to M0, beside the top tier
     - VSD's rules, and 6 nm to ACT_T, 4 nm to SDCON
   * - VMERGE
     - 114
     - Top contact to bottom contact
     - 16 × 12 nm, inside both contacts

With both devices over one footprint a row needs one diffusion band, so it is 120 nm
tall and BPR.2, the space between rails, is 88 nm.


Audit against the KLayout deck
------------------------------

The translation was checked by running both tools over the same layouts.
``tests/data/cfet/static`` holds 13 base layouts from chipforge_cfet - its four
cells in both sheet widths, an array of each bitcell, and a routing pattern for the
layers no cell draws - and ``mutants.tsv``, 5,116 lines, each a base with one shape
moved, grown or shrunk by 1, 3 or 8 nm, bent, or deleted. Each line records the rules
KLayout reports for the mutant and the rules this PDK reports. On 4,796 lines they are
the same. The other 320 differ on one rule each, and only on the two rules this PDK
reads differently on purpose:

* **A bend** (BPR.4, GATE.4, DUMMY.3, GCUT.5, ACT_T.5, ACT_B.5, SDCON.3, SDCON_B.3,
  VSD.3, VSDB.3, M0.6, M1.6, M2.6 and the tier dummies' .3). ``cfet.lydrc`` reads each
  drawn polygon (``dup.raw.non_rectangles``); ``not_rectangle`` reads the merged layer.
  Two rectangles that abut into an L are a bend here and not there (195 lines); a bent
  polygon that a neighbour squares off is a bend there and not here (16 lines). The
  merged reading is the one that follows the shape on the mask.
* **GATE.2**, an exact 28 nm gate space. ``cfet.lydrc`` writes it as
  ``space(projection) != 28.nm``, which also reports every stretch of a gate's side
  with no gate 28 nm away: the two ends of every row - two markers on any layout,
  which chipforge_cfet's own sign-off discounts - and a gate that runs past its
  neighbour (109 lines). This PDK reads the rule as :doc:`gt2n` does, without the
  pitch frame: two gates closer than 28 nm, and two gates that face each other across
  more than 28 nm within 1 µm, as the gate missing between them. A gate shorter than
  both its neighbours leaves them facing 70 nm apart past its end and is reported by
  both tools. A clean layout reports nothing.

``tests/cfet.rs`` replays every line, and checks that the two columns differ on
those rules alone.

Five readings follow ``cfet.lydrc`` where :doc:`gt2n` or the check's default would
read otherwise:

* **Exact widths** are read from both sides. KLayout's ``width(projection) != w`` is
  silent on a part that is too wide where the shape is no longer than ``w`` the other
  way - a 22 × 12 nm VG - so ``cfet.lydrc`` pairs a width check with an opening of
  the layer. ``exact_width`` reports both.
* **Corner-to-corner spacings** (M0.5, M1.5, M2.5, V0.6, V1.6) apply to two shapes
  that face each other nowhere: ``space(d, euclidian, projecting < 1.dbu)`` there,
  ``min_space`` with ``facing: none`` here. Two corners exactly in line answer to the
  rule.
* **Shapes that abut** across a two-layer spacing are a violation in KLayout, whose
  ``separation`` reports a zero gap. ``min_space`` passes shapes that abut along a
  run, so each such rule also forbids the edge the two would share (GCUT.ACT.1,
  ACT_T.BPR.1, ACT_B.BPR.1, SDCON.GATE.1, SDCON_B.GATE.1, VG.ACT.1) or the touch
  itself (VSDB.6, VSDB.7, VBPRT.6, VBPRT.7). VBPRT.7 has no overlap companion in
  ``cfet.lydrc``: a rail via over a bottom sheet is not its violation.
* **ACT_T.6 and ACT_B.6**: a sheet's end must touch DUMMY or its own tier's break. A
  break that meets part of the end is enough, where GT2N's ACT.6 here asks for the
  whole edge. **GCUT.7** selects a cut's vertical edges that interact with the
  vertical edges of the gate no DUMMY covers.
* **SDCON.2 and SDCON_B.2** exempt two rail contacts from each other: a contact a
  rail via touches runs to the row's edge and meets the mirrored row's there. The
  rule is measured among the signal contacts, and from each of those to a rail
  contact.


Test patterns
-------------

The mutants reach 108 of the 115 rules. ``gen/cfet`` draws patterns for the other
seven (GCUT.8, M1.5, M2.2, M2.5, V0.6, V1.M1.EN, V1.M2.EN) and for what a 1 nm move
does not settle: shapes that abut, overlap or meet at a corner, the rail contacts
SDCON.2 exempts, a bend drawn in two pieces, and a row of gates with ragged ends.
Each of these was also run through ``cfet.lydrc``, which agrees on every pattern but
the bends and GATE.2.

.. code-block:: console

   just gen-testdata-for cfet        # the drawn patterns
   python gen/cfet/mutants.py        # the static corpus

``gen/cfet/mutants.py`` needs chipforge_cfet importable, ``klayout`` on the path and
a built ``gdscheck``. It runs both tools and stops, writing nothing, if they differ
on any rule but a bend or GATE.2. ``--thin-bitcell <flavor>=<gds>`` adds an array of
another thin bitcell to the bases; two of the bases are arrays of area-minimal thin
bitcells solved with CPCell.
