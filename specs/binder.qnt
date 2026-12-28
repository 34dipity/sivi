module binder_model {
  // Whether a slot's capacity refuses a block, which the probe switches off.
  const CAPACITY: bool

  type Kind = Paragraph | ListBlock | LongList | DeepList | Image | Code | Table | Quote
  type Binding = Title | Subtitle | Section(int) | Flow
  type Phase = Start | Titled | Flowing | InSection(int)
  type Input = TitleHeading | SectionHeading | Block(Kind)
  type Refusal = None | LateTitle | SectionCount | SectionRequired(int) | SectionKind | FlowKind | Capacity

  var master: str
  var missing: int
  var previous: int
  pure def slotsOf(name: str): Set[int] = if (name == "synthetic") 0.to(4) else 0.to(2)
  val SLOTS = slotsOf(master)
  pure val OTHER_KINDS = Set(ListBlock, LongList, DeepList, Code, Table, Quote)
  pure val NONE = -1
  // Where a count stops growing, which keeps the state finite; no trace reaches it.
  pure val SATURATION = 16

  pure def firstMissing(name: str, counts: int -> int): int =
    if (name == "synthetic") NONE
    else if (counts.get(0) == 0) 0
    else if (name == "figure" and counts.get(1) == 0) 1 else NONE

  def binds(s: int): Binding =
    if (s == 0) Title
    else if (master == "comparison") Section(s)
    else if (master == "figure") Flow
    else if (s == 1) Subtitle else if (s == 4) Section(1) else Flow

  pure def listKind(k: Kind): bool = k == ListBlock or k == LongList or k == DeepList
  def accepts(s: int, k: Kind): bool =
    if (s == 0) false
    else if (master == "figure") (if (s == 1) k == Image else k == Paragraph)
    else if (master == "comparison") k == Paragraph or listKind(k) or k == Table
    else if (s == 1) k == Paragraph
    else if (s == 3) k == Image
    else k == Paragraph or listKind(k)

  // The most blocks a slot holds, or NONE for no limit.
  def capacity(s: int): int =
    if (master == "comparison" or s == 0) NONE
    else if (master == "figure") 1
    else if (s == 2) 2 else if (s == 3) 1 else if (s == 4) 2 else NONE

  def follows(s: int): int =
    if (master == "figure" and s == 2) 1 else if (s == 3) 2 else NONE

  def sectionSlot(number: int): int =
    SLOTS.fold(NONE, (acc, s) => if (acc == NONE and binds(s) == Section(number)) s else acc)

  pure def firstSlot(candidates: Set[int]): int =
    candidates.fold(NONE, (acc, s) => if (acc == NONE or s < acc) s else acc)

  def hasRoom(s: int, count: int): bool =
    not(CAPACITY) or capacity(s) == NONE or count < capacity(s)

  def admits(s: int, count: int, k: Kind): bool = accepts(s, k) and hasRoom(s, count)
    and (master != "comparison" or k != DeepList)

  def choose(count: int -> int, lastSlot: int, k: Kind): int = {
    val follower = firstSlot(SLOTS.filter(s => follows(s) == lastSlot))
    if (lastSlot != NONE and follower != NONE and binds(follower) == Flow and admits(follower, count.get(follower), k))
      follower
    else
      firstSlot(SLOTS.filter(s => binds(s) == Flow and admits(s, count.get(s), k)))
  }

  def anyFlowAccepts(k: Kind): bool = SLOTS.exists(s => binds(s) == Flow and accepts(s, k))

  def sectionNumber(s: int): int =
    match binds(s) { Section(n) => n | _ => NONE }

  def openingSection(k: Kind): int = {
    val sections = SLOTS.filter(s => sectionNumber(s) != NONE and accepts(s, k) and hasRoom(s, 0))
    val fitting = sections.filter(s => admits(s, 0, k))
    val candidates = if (fitting.size() == 0) sections else fitting
    firstSlot(candidates.map(s => sectionNumber(s)))
  }

  var phase: Phase
  var filled: int -> int
  var last: int
  var input: Input
  var bound: int
  var refusal: Refusal

  pure def grow(count: int -> int, s: int): int -> int =
    count.set(s, if (count.get(s) < SATURATION) count.get(s) + 1 else SATURATION)

  action startWith(name: str): bool = all {
    master' = name,
    previous' = NONE,
    missing' = firstMissing(name, slotsOf(name).mapBy(_ => 0)),
    phase' = Start,
    filled' = slotsOf(name).mapBy(_ => 0),
    last' = NONE,
    input' = TitleHeading,
    bound' = NONE,
    refusal' = None,
  }

  action init = {
    nondet name = Set("synthetic", "figure", "comparison").oneOf()
    startWith(name)
  }

  action bind(read: Input, s: int, after: Phase, fills: bool): bool = all {
    master' = master,
    previous' = last,
    missing' = firstMissing(master, if (fills) grow(filled, s) else filled),
    phase' = after,
    filled' = if (fills) grow(filled, s) else filled,
    last' = s,
    input' = read,
    bound' = s,
    refusal' = None,
  }

  action refuse(read: Input, reason: Refusal): bool = all {
    master' = master,
    previous' = last,
    missing' = missing,
    phase' = phase,
    filled' = filled,
    last' = last,
    input' = read,
    bound' = NONE,
    refusal' = reason,
  }

  // `#`: only the first block of the slide, into the title slot.
  action readTitle =
    if (phase == Start) bind(TitleHeading, 0, Titled, true) else refuse(TitleHeading, LateTitle)

  // `##`: the next section number, into its slot, which the heading labels without filling.
  action readSection = {
    val number = match phase { InSection(n) => n + 1 | _ => 1 }
    val s = sectionSlot(number)
    if (s == NONE) refuse(SectionHeading, SectionCount) else bind(SectionHeading, s, InSection(number), false)
  }

  // A block inside a section goes to the section's slot or nowhere.
  action readInSection(number: int, k: Kind): bool = {
    val s = sectionSlot(number)
    if (s == NONE) refuse(Block(k), SectionCount)
    else if (admits(s, filled.get(s), k)) bind(Block(k), s, InSection(number), true)
    else if (accepts(s, k)) refuse(Block(k), Capacity)
    else refuse(Block(k), SectionKind)
  }

  // A block of the flow: the subtitle right after the title, else the slot the slot rules choose.
  action readFlow(k: Kind): bool =
    if (phase == Titled and binds(1) == Subtitle and k == Paragraph and filled.get(1) == 0)
      bind(Block(k), 1, Flowing, true)
    else {
      val s = choose(filled, last, k)
      val section = openingSection(k)
      if (s != NONE) bind(Block(k), s, Flowing, true)
      else if (anyFlowAccepts(k)) refuse(Block(k), Capacity)
      else if (section != NONE) refuse(Block(k), SectionRequired(section))
      else refuse(Block(k), FlowKind)
    }

  action readBlock(k: Kind): bool =
    match phase { InSection(n) => readInSection(n, k) | _ => readFlow(k) }

  action step = any {
    readTitle,
    readSection,
    readBlock(Paragraph),
    readBlock(Image),
    nondet k = OTHER_KINDS.oneOf()
    readBlock(k),
  }

  // Every slot holds at most its capacity.
  val capacityKept = SLOTS.forall(s => capacity(s) == NONE or filled.get(s) <= capacity(s))

  // The title and the subtitle bind at most once, and the title only as the first block.
  val headingsOnce = and {
    filled.get(0) <= 1,
    (binds(1) == Subtitle) implies (filled.get(1) <= 1),
    (bound == 0) implies (phase == Titled and SLOTS.forall(s => s == 0 or filled.get(s) == 0)),
  }

  // A bound block went to a slot that accepts its kind, except a section heading, which labels its slot.
  val boundAccepted = match input {
    | Block(k) => bound == NONE or accepts(bound, k)
    | SectionHeading => bound == NONE or binds(bound) == Section(1) or binds(bound) == Section(2)
    | TitleHeading => bound == NONE or bound == 0
  }

  val refusalNamed = (refusal != None implies bound == NONE)
    and (match refusal {
      | SectionRequired(n) => n == 1 and master == "comparison" and (match input {
          | Block(k) => accepts(sectionSlot(n), k)
          | _ => false
        })
      | SectionKind => match phase { InSection(_) => true | _ => false }
      | FlowKind => match phase { InSection(_) => false | _ => true }
      | _ => true
    })

  // Inside a section every bound block went to the section's slot.
  val sectionKept = match phase {
    | InSection(n) => bound == NONE or bound == sectionSlot(n)
    | _ => true
  }

  val requiredKept = and {
    missing == NONE or missing == 0 or missing == 1,
    (missing == 0) == (master != "synthetic" and filled.get(0) == 0),
    (missing == 1) == (master == "figure" and filled.get(0) == 1 and filled.get(1) == 0),
  }

  val safe = capacityKept and headingsOnce and boundAccepted and refusalNamed and sectionKept and requiredKept

  // The outcomes every simulation must reach.
  val boundFollower = previous != NONE and bound != NONE and follows(bound) == previous
  val fallback = master == "synthetic" and previous == 2 and bound == 2
  val imageMissing = master == "figure" and missing == 1
  val subtitleBound = master == "synthetic" and bound == 1
  val sectionRefused = refusal == SectionCount
  val secondSection = master == "comparison" and phase == InSection(2) and bound == 2
  val refusedCapacity = refusal == Capacity
  val longListBound = master == "comparison" and input == Block(LongList) and bound != NONE
  val depthRefused = master == "comparison" and input == Block(DeepList) and refusedCapacity
  val sectionRequired = refusal == SectionRequired(1)
  val sectionKindRefused = refusal == SectionKind
  val flowKindRefused = refusal == FlowKind
  val refusedNoSlot = sectionRequired or sectionKindRefused or flowKindRefused
  val sectionBound = bound == 4
  val titleRefused = refusal == LateTitle
}

// The automaton as the binder implements it.
module binder {
  import binder_model(CAPACITY = true).*

  run reasonTest = startWith("comparison")
    .then(readBlock(Paragraph))
    .then(all { assert(sectionRequired), readBlock(Image) })
    .then(all { assert(flowKindRefused), readSection })
    .then(readBlock(Image))
    .then(all { assert(sectionKindRefused), init })

  run figureTest = startWith("figure")
    .then(readTitle)
    .then(all { assert(imageMissing), readBlock(Image) })
    .then(readBlock(Paragraph))
    .then(all { assert(boundFollower and missing == NONE), init })

  run comparisonTest = startWith("comparison")
    .then(readSection)
    .then(readBlock(Table))
    .then(readSection)
    .then(all { assert(secondSection), readBlock(DeepList) })
    .then(all { assert(depthRefused), readBlock(LongList) })
    .then(all { assert(longListBound and secondSection and filled.get(2) == 1), readBlock(ListBlock) })
    .then(all { assert(filled.get(1) == 1 and filled.get(2) == 2), init })

  run fallbackTest = startWith("synthetic")
    .then(readBlock(ListBlock))
    .then(readBlock(Paragraph))
    .then(all { assert(fallback), init })

  run subtitleTest = startWith("synthetic")
    .then(readTitle)
    .then(readBlock(Paragraph))
    .then(readBlock(Image))
    .then(readBlock(Paragraph))
    .then(readBlock(ListBlock))
    .then(readBlock(Image))
    .then(all {
      assert(filled.get(0) == 1 and filled.get(1) == 1 and filled.get(2) == 2 and filled.get(3) == 1),
      assert(refusal == Capacity),
      init,
    })

  run sectionTest = startWith("synthetic")
    .then(readTitle)
    .then(readSection)
    .then(readBlock(ListBlock))
    .then(readBlock(Code))
    .then(readSection)
    .then(all {
      assert(phase == InSection(1) and filled.get(4) == 1 and refusal == SectionCount),
      init,
    })
}

// The automaton without capacities, which must break `safe`.
module binder_probe {
  import binder_model(CAPACITY = false).*

  // Without capacities a second image fills the image slot past its one block.
  run overfillTest = startWith("synthetic")
    .then(readTitle)
    .then(readBlock(Image))
    .then(readBlock(Image))
    .then(all {
      assert(filled.get(3) == 2 and not(capacityKept)),
      init,
    })
}
