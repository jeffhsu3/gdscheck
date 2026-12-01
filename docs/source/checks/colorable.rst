.. SPDX-FileCopyrightText: 2026 aesc silicon
..
.. SPDX-License-Identifier: AGPL-3.0-or-later

colorable
=========

Multi-patterning mask colourability check: builds the conflict graph of merged regions on
a layer whose Euclidean spacing is strictly less than ``value`` µm, and flags any
connected component (or, for 2-colouring, any odd-cycle vertex) that cannot be properly
``k``-coloured.


Semantics
---------

Merged regions of ``layers[0]`` are stitched across tile borders so every connected shape
has one global identity independent of tile size. Two distinct regions share a conflict
edge when their Euclidean closest approach is strictly less than ``value`` µm (the
same-colour optical spacing limit of a multi-patterned mask).

* When ``colors`` is ``2`` (default, e.g. LELE double patterning), exact BFS
  bipartiteness checking runs over each connected component. On any odd cycle, the exact
  cycle vertices are traced back to their lowest common ancestor in the BFS tree and
  flagged.
* When ``colors`` is ``3`` or more (e.g. LELELE triple patterning), each component with
  more than ``colors`` vertices is solved by highest-degree-first backtracking; any
  uncolourable component flags all of its participating regions.


Layers
------

One layer: the uncoloured geometry to test for colourability.


Parameters
----------

``colors``
   Optional integer ``>= 2`` (default ``2``): number of available masks.


Violation markers
-----------------

One point marker per flagged region, at its stitched representative point.


Example
-------

.. code-block:: yaml

    - id: M0.MP.ODD.1
      check: colorable
      layers: [M0.raw.d]
      value: 0.014
      params:
        colors: 2
