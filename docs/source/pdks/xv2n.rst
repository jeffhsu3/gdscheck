.. SPDX-FileCopyrightText: 2026 aesc silicon
..
.. SPDX-License-Identifier: AGPL-3.0-or-later

XV2N
====


Overview
--------

``xv2n`` ("cross-vendor 2 nm") is an experimental, mix-and-match-aware PDK built on
:doc:`gt2n`'s 2 nm nanosheet + backside-power stack, modelling what happens to a
2 nm design rule deck when relaxed-pitch or implant layers are exposed on Canon's
FPA-6400ES6a KrF scanner alongside ASML EUV, ArFi, and KrF tools.

Unchanged FEOL, MOL, M0–M11, and BV0–BM2 rules reuse ``gt3`` and ``gt2n``'s decks
directly (with V1–V5 ``.7``/``.8`` tightened to require cuts wholly inside both metals).
On top of that baseline, ``xv2n`` adds five sections:

* **Section B — Relaxed-pitch layers** (``relaxed_beol``, ``relaxed_backside``): width,
  spacing, corner-to-corner spacing, area, and rectangle checks for V11–RDL and
  BV2–BRDL, exempting metrology geometry inside ``XVTGT`` (300/0).
* **Section C — Overlay-corner via rules** (``xv_vias_p0``, ``xv_vias_p1_{opt,nom,pes}``):
  enclosure along the wire (``EN.1``), borderless landed overlap under worst-case
  ``±shift`` (``OV.1``), and draw-inside checks (``IN.1``) across all twelve V11–RDL
  and BV2–BRDL via–metal edges.
* **Section D — In-die overlay target coverage** (``xv_targets``, chip level): every
  point of the chip must lie within 3,250 µm (slit) × 5,500 µm (scan) of an ``XVTGT``
  marker containing a whole shape from each layer of a cross-vendor alignment edge (``M12/V11`` and
  ``BM3/BV2``).
* **Section E — DUV/EUV multi-patterning colouring** (``mpt``, ``mpt_colored``):
  2-mask EUV LELE on ``M0``, ``V0``, ``V1``, ``M2``, ``V2`` (same-colour 14 nm,
  different-colour 12 nm, stitch 16 × 12 nm on ``M0``/``M2``) and 2-mask DUV ArFi LELE
  on ``BV0`` (same-colour 44 nm, different-colour 32 nm). Physical wafer geometry is
  the union of uncoloured (datatype 0) and explicit colour masks (datatypes 1–2), so
  all baseline checks and connectivity work seamlessly on pre-coloured and uncoloured
  layouts alike. Uncoloured regions must meet the minimum possible spacing (12 nm EUV, 32 nm ArFi)
  and are checked for 2-colourability (odd-cycle
  detection via :doc:`../checks/colorable`).
* **Section F — Memory redundancy, MBIST/BISR wrapper, and eFuse**
  (``memory_common``, ``memory_{base,spares3,spares4,spares5}``, ``memory_chip``):
  redundant row (``REDROW``, 311/0) and column (``REDCOL``, 312/0) bands for
  ``MEMARRAY`` (310/0) regions ≥ 25 µm², sub-bank area ceiling (≤ 160,000 µm²),
  ``XVTGT`` array keepout, ``MBIST`` (313/0) wrapper coverage/collar/periphery area,
  and ``EFUSE`` (314/0) area, blow-zone keepout, programming power hookup, and
  chip-level presence. Spare counts (2–5) and collar widths (500–860 nm) scale with
  the profile/corner's cross-vendor SRAM overlay delta.


Profiles, corners, and suites
-----------------------------

Three tool-binding profiles and three overlay corners (``opt``, ``nom``, ``pes``) are
exposed as named suites:

.. list-table::
   :header-rows: 1

   * - Suite
     - Profile / corner
     - Level
     - Notes
   * - ``main`` / ``p1_nom``
     - P1 nominal
     - block
     - Default: V12–RDL and BM3–BRDL on Canon KrF; 2 spares / 500 nm MBIST collar
   * - ``p0``
     - P0 reference
     - block
     - All-ASML reference; matches GT2N enclosures across all corners
   * - ``p1_opt`` / ``p1_pes``
     - P1 opt / pes
     - block
     - Cross-vendor V11.M12 & BV2.BM3 corners; ``p1_pes`` scales to 3 spares / 620 nm
   * - ``p2_opt`` / ``p2_nom`` / ``p2_pes``
     - P2 opt / nom / pes
     - block
     - P1 plus implants (NSEL/PSEL/VT) on Canon KrF (20 / 23.5 / 28.5 nm); 3 / 4 / 5 spares
   * - ``cell``, ``cell_p0``, ``cell_p2_{opt,nom,pes}``
     - P1 / P0 / P2
     - cell
     - Standard-cell runs; skips abutment (``BPR.3``, ``ACT.2``, ``NSEL.2``, ``PSEL.2``), memory, and chip rules
   * - ``chip``
     - P1 nominal
     - chip
     - Adds Section D (``XV.TGT.1``) and chip-level ``MEM.FUSE.1``
   * - ``mpt`` / ``mpt_colored``
     - all
     - any
     - Section E alone; ``mpt_colored`` forbids uncoloured datatype 0 shapes (``COL.1``)
   * - ``memory``
     - P1 nominal
     - block
     - Section F memory redundancy, MBIST, and eFuse rules alone
